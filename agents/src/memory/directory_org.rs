//! What an organisation opens through its teams, changes to it in one step, and its logo and banner.
//!
//! A chat or artifact is shared with a team by the team's id in its `members`, like the id of a user:
//! [`listed`] and [`role`] look it up. A project is given to a team in the team's own file
//! ([`Org::team_with_project`]). Who comes into the team or leaves it gains or loses all of it at once.
//!
//! A logo or banner is an image file beside `org.json`, and a record of its own for the reason given in
//! `directory_picture.rs`. `Org::logo` and `Org::banner` say whether there is one.

use super::*;

impl Org {
    /// Whether one of `teams` is a team of this organisation with `user`, who is still in the organisation
    pub(super) fn in_teams(&self, teams: &[String], user: &str) -> bool {
        self.role_of(user).is_some() && self.teams.iter().any(|team| teams.contains(&team.id) && team.users.iter().any(|one| one == user))
    }

    /// Whether a team of `user`, who is still in the organisation, works on the project
    pub fn team_with_project(&self, project: &str, user: &str) -> bool {
        self.role_of(user).is_some() && self.teams.iter().any(|team| team.projects.iter().any(|one| one == project) && team.users.iter().any(|one| one == user))
    }

    /// Takes the user out of the organisation and all its teams
    pub fn drop_member(&mut self, user: &str) {
        self.members.retain(|member| member.user != user);
        self.teams.iter_mut().for_each(|team| team.drop_user(user));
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

    fn file(self) -> &'static str {
        if self == Self::Logo { "logo" } else { "banner" }
    }

    fn version(self, org: &mut Org) -> &mut Option<String> {
        if self == Self::Logo { &mut org.logo } else { &mut org.banner }
    }

    pub(super) fn native(self, id: &str) -> Result<Option<String>> {
        picture::read_picture(&org_dir(id), self.file())
    }

    pub(super) fn write_native(self, id: &str, text: &str) -> Result<()> {
        picture::write_picture(&org_dir(id), self.file(), text)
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
            picture::remove_picture(&org_dir(id), self.file())?;
        }
        Ok(org)
    }
}
