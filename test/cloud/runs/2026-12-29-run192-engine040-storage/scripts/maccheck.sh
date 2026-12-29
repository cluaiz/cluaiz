# type check of delete.rs for macOS and Windows, with stand-ins for the two things it takes from the crate
O=${1:-/dev/shm/r192}/mac; . ~/.cargo/env; rm -rf $O; mkdir -p $O/src; cd $O
cat > Cargo.toml <<'T'
[package]
name = "maccheck"
version = "0.0.0"
edition = "2021"
[workspace]
[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
[target.'cfg(not(target_os = "macos"))'.dependencies]
trash = "5.4.2"
[target.'cfg(all(unix, not(target_os = "macos")))'.dependencies]
libc = "0.2"
[target.'cfg(target_os = "macos")'.dependencies]
objc2-foundation = { version = "0.3.2", default-features = false, features = ["std", "NSError", "NSFileManager", "NSString", "NSURL"] }
T
cp ${1:-/dev/shm/r192}/delete.rs src/delete.rs
cat > src/lib.rs <<'T'
pub mod delete;
pub mod serving { pub fn merge_flat<T: Clone + serde::Serialize + serde::de::DeserializeOwned>(now: &T, patch: &serde_json::Map<String, serde_json::Value>) -> Result<T, String> { let mut v = serde_json::to_value(now).unwrap(); for (k, x) in patch { v[k] = x.clone(); } serde_json::from_value(v).map_err(|e| e.to_string()) } }
#[derive(Default)] pub struct Settings { pub delete: delete::DeleteSettings }
impl Settings { pub fn current() -> Self { Self::default() } }
T
rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc 2>&1 | tail -1
for t in aarch64-apple-darwin x86_64-pc-windows-msvc; do echo "== $t"; cargo check --all-targets --target $t 2>&1 | grep -E "^(warning|error)|-->|Finished|^ *[|=]" | head -40; done
echo "== linux"; cargo test 2>&1 | grep -E "^(warning|error)|-->|test |panicked" | head -40
