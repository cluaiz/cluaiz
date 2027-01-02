//! What the people of an organisation set up in it: its teams, and its logo and banner.
//!
//! A team is a named list of people of one organisation. Its id stands in the `members` of a chat or project
//! like the id of a person, so sharing with a team needs no rule of its own: [`listed`] and [`role`] look it up,
//! and who comes into the team or leaves it gains or loses all of it at once.
//!
//! A logo or banner is one data URL in `orgs/<id>/logo.txt` or `banner.txt`, and a record of its own for the
//! reason given in `directory_picture.rs`. `Org::logo` and `Org::banner` say whether there is one.

use super::*;

const TEAM: &str = "team_";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Users of the organisation, its owner too
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub created: String,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl Team {
    /// The id is made here once and never given again: what a deleted team was named in stays closed
    pub fn new(name: String) -> Self {
        let part: String = uuid::Uuid::new_v4().simple().to_string().chars().take(16).collect();
        Self { id: format!("{TEAM}{part}"), name, created: now(), ..Default::default() }
    }
}

/// Whether an id in a list of members is a team's. No user gets such an id
pub fn is_team(id: &str) -> bool {
    id.starts_with(TEAM)
}

impl Org {
    /// Whether one of `teams` is a team of this organisation with `user`, who is still in the organisation
    pub(super) fn in_teams(&self, teams: &[String], user: &str) -> bool {
        self.role_of(user).is_some() && self.teams.iter().any(|team| teams.contains(&team.id) && team.members.iter().any(|member| member == user))
    }

    /// Takes the user out of the organisation and all its teams
    pub fn drop_member(&mut self, user: &str) {
        self.members.retain(|member| member.user != user);
        self.teams.iter_mut().for_each(|team| team.members.retain(|member| member != user));
    }
}

/// Whether the list `members` of a thing of `org` names `user`, or a team of `org` the user is in
pub fn listed(members: &[String], org: &str, user: &str) -> Result<bool> {
    if members.iter().any(|member| member == user) {
        return Ok(true);
    }
    if !members.iter().any(|member| is_team(member)) {
        return Ok(false);
    }
    match self::org(org) {
        Err(error) if unreadable::is(&error) => Ok(false),
        found => Ok(found?.is_some_and(|org| org.in_teams(members, user))),
    }
}

/// Whether `id` can stand in the list of a thing of `org`: a person in it, or one of its teams
pub fn can_be_listed(org: &str, id: &str) -> Result<bool> {
    if is_team(id) {
        return Ok(self::org(org)?.is_some_and(|org| org.teams.iter().any(|team| team.id == id)));
    }
    in_org(org, id)
}

/// Reads, changes and saves an organisation in one step, so that two changes at once both stay. None: there is
/// no such organisation. An error of `change` saves nothing
pub fn change_org<E>(id: &str, change: impl FnOnce(&mut Org) -> std::result::Result<(), E>) -> Result<Option<std::result::Result<Org, E>>> {
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let Some(mut org) = org(id)? else { return Ok(None) };
    if let Err(refused) = change(&mut org) {
        return Ok(Some(Err(refused)));
    }
    save_org(&org)?;
    Ok(Some(Ok(org)))
}

/// The user left by themselves: the organisation is not their working one any more
pub fn forget_org(user: &str, org: &str) -> Result<()> {
    update_user(user, |user| {
        user.active_org.take_if(|active| active == org);
        user.joined.retain(|joined| joined != org);
    })?;
    Ok(())
}

/// A picture of an organisation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrgPicture {
    Logo,
    Banner,
}

impl OrgPicture {
    pub(super) const KINDS: [&'static str; 2] = ["org_logo", "org_banner"];

    pub(super) fn of_kind(kind: &str) -> Option<Self> {
        match kind {
            "org_logo" => Some(Self::Logo),
            "org_banner" => Some(Self::Banner),
            _ => None,
        }
    }

    fn kind(self) -> &'static str {
        Self::KINDS[self as usize]
    }

    fn file(self, id: &str) -> PathBuf {
        org_dir(id).join(if self == Self::Logo { "logo.txt" } else { "banner.txt" })
    }

    fn version(self, org: &mut Org) -> &mut Option<String> {
        if self == Self::Logo { &mut org.logo } else { &mut org.banner }
    }

    pub(super) fn native(self, id: &str) -> Result<Option<String>> {
        picture::read_picture(&self.file(id))
    }

    pub(super) fn write_native(self, id: &str, text: &str) -> Result<()> {
        picture::write_picture(&self.file(id), text)
    }

    /// The picture and its version
    pub fn read(self, id: &str) -> Result<Option<(String, String)>> {
        let Some(version) = org(id)?.and_then(|mut org| self.version(&mut org).take()) else { return Ok(None) };
        let text = if records::default_files_primary()? { self.native(id)? } else { records::get(self.kind(), id)? };
        Ok(text.map(|text| (version, text)))
    }

    /// Saves the picture, or removes it with None. The caller has checked that the data URL holds an image
    pub fn set(self, id: &str, text: Option<&str>) -> Result<Org> {
        let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
        let mut org = org(id)?.context("Organisation not found")?;
        if let Some(text) = text {
            picture::check(text)?;
            records::put_native(self.kind(), id, id, text)?;
            self.write_native(id, text)?;
        }
        *self.version(&mut org) = text.map(picture::version_of);
        save_org(&org)?;
        if text.is_none() {
            records::delete_native(self.kind(), id)?;
            picture::remove_picture(&self.file(id))?;
        }
        Ok(org)
    }
}
