use super::*;
use crate::memory::{EventStore, NewEvent};
use super::super::super::Generic;
use std::sync::{Arc, Barrier};

fn stores() -> Result<(std::path::PathBuf, Generic<SqlBackend>, Generic<SqlBackend>)> {
    let path=std::env::temp_dir().join(format!("cluaiz-atomic-{}.db",uuid::Uuid::new_v4().simple()));
    let url=format!("sqlite:{}",path.to_string_lossy().replace('\\',"/"));
    let connect=|| SqlBackend::connect(&url,std::time::Duration::from_secs(10)).map(Generic::new);
    Ok((path,connect()?,connect()?))
}

#[test]
fn concurrent_client_retries_are_deduplicated_inside_the_lock() -> Result<()> {
    let (path,a,b)=stores()?;
    let barrier=Arc::new(Barrier::new(2));
    let writers:Vec<_>=[a,b].into_iter().map(|store| {
        let barrier=barrier.clone();
        std::thread::spawn(move || -> Result<Generic<SqlBackend>> {
            barrier.wait();
            for i in 0..40 {
                let event=NewEvent::new("message",serde_json::json!({"text":format!("event-{i}")})).with_id(format!("shared-{i}"));
                store.append("client-retry",vec![event.clone(),event])?;
            }
            Ok(store)
        })
    }).collect();
    let stores=writers.into_iter().map(|writer| writer.join().map_err(|_| anyhow::anyhow!("writer panicked"))?).collect::<Result<Vec<_>>>()?;
    let events=stores[0].read("client-retry")?.events;
    assert_eq!(events.len(),40);
    assert_eq!(events.iter().map(|event|event.seq).collect::<Vec<_>>(),(1..=40).collect::<Vec<_>>());
    assert_eq!(events.iter().map(|event|&event.id).collect::<HashSet<_>>().len(),40);
    for store in stores { let pool=store.backend.pool.clone(); block(async move {pool.close().await}); }
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn failed_batch_rolls_back_and_releases_the_session_writer() -> Result<()> {
    let (path,a,b)=stores()?;
    let pool=a.backend.pool.clone();
    block(async move {
        sqlx::query("CREATE TRIGGER reject_event BEFORE INSERT ON cluaiz_events WHEN NEW.id='denied' BEGIN SELECT RAISE(FAIL,'injected'); END").execute(&pool).await
    })?;
    let event=|id:&str| NewEvent::new("message",serde_json::json!({"text":id})).with_id(id);
    assert!(a.append("rollback",vec![event("first"),event("denied")]).is_err());
    assert!(b.read("rollback")?.events.is_empty());
    let appended=b.append("rollback",vec![event("after")])?;
    assert_eq!(appended.len(),1);
    assert_eq!(appended[0].seq,1);
    assert_eq!(a.read("rollback")?.events,appended);
    for store in [a,b] { let pool=store.backend.pool.clone(); block(async move {pool.close().await}); }
    std::fs::remove_file(path)?;
    Ok(())
}
