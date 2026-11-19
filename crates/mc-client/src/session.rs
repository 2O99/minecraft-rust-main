//! `net.minecraft.util.Session`: who the player is to servers and to the
//! session service.

/// `Session`.
#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    /// `getUsername`.
    pub username: String,
    /// `getPlayerID`: the profile's UUID, or the username for an offline
    /// session.
    pub player_id: String,
    /// `getToken`: the access token the session service checks; none for
    /// an offline session.
    pub token: Option<String>,
    /// `Session.Type` by name: "legacy" or "mojang".
    pub user_type: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("username", &self.username)
            .field("player_id", &self.player_id)
            .field("token", &self.token.as_ref().map(|_| ".."))
            .field("user_type", &self.user_type)
            .finish()
    }
}

impl Session {
    /// `Main`: `new Session(username, uuid ?: username, accessToken,
    /// userType)`.
    pub fn new(
        username: String,
        uuid: Option<String>,
        token: Option<String>,
        user_type: String,
    ) -> Self {
        Session {
            player_id: uuid.unwrap_or_else(|| username.clone()),
            username,
            token,
            user_type,
        }
    }

    /// A session with no account behind it (`--userType` defaults to
    /// "legacy").
    pub fn offline(username: String) -> Self {
        Session::new(username, None, None, "legacy".into())
    }

    /// `func_148256_e().getId()`, written as `UUIDTypeAdapter` writes it
    /// (no dashes); none when the player id is not a UUID.
    pub fn profile_id(&self) -> Option<String> {
        undashed_uuid(&self.player_id)
    }
}

/// `UUIDTypeAdapter.fromString` then `fromUUID`: a UUID with or without
/// its dashes, as 32 lowercase hex digits.
pub fn undashed_uuid(s: &str) -> Option<String> {
    let groups: Vec<&str> = s.split('-').collect();
    let shaped = match groups.as_slice() {
        [one] => one.len() == 32,
        [a, b, c, d, e] => [a.len(), b.len(), c.len(), d.len(), e.len()] == [8, 4, 4, 4, 12],
        _ => false,
    };
    let hex: String = groups.concat();
    (shaped && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
}

/// The dashed form (`UUID.toString`) of an undashed UUID.
pub fn dashed_uuid(undashed: &str) -> String {
    if undashed.len() != 32 {
        return undashed.to_string();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &undashed[..8],
        &undashed[8..12],
        &undashed[12..16],
        &undashed[16..20],
        &undashed[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_id_defaults_to_the_name() {
        let s = Session::offline("Player123".into());
        assert_eq!(s.player_id, "Player123");
        assert_eq!(s.user_type, "legacy");
        assert_eq!(s.profile_id(), None);
        let s = Session::new(
            "Notch".into(),
            Some("069A79F4-44E9-4726-A5BE-FCA90E38AAF5".into()),
            Some("t".into()),
            "mojang".into(),
        );
        assert_eq!(
            s.profile_id().as_deref(),
            Some("069a79f444e94726a5befca90e38aaf5")
        );
        assert!(!format!("{s:?}").contains("\"t\""));
    }

    #[test]
    fn uuids_parse_with_or_without_dashes() {
        assert_eq!(
            undashed_uuid("069a79f444e94726a5befca90e38aaf5").as_deref(),
            Some("069a79f444e94726a5befca90e38aaf5")
        );
        assert_eq!(undashed_uuid("069a79f4-44e9-4726-a5be-fca90e38aaf"), None);
        assert_eq!(undashed_uuid("069a79f444e94726a5befca90e38aafz"), None);
        assert_eq!(
            dashed_uuid("069a79f444e94726a5befca90e38aaf5"),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );
    }
}
