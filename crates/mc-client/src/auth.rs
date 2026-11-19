//! Signing in with a Microsoft account, and the session service's
//! `joinServer` (authlib's `YggdrasilMinecraftSessionService`).
//!
//! The reference client never signs in by itself: the launcher hands it the
//! session on the command line (`Main`: `--username`, `--uuid`,
//! `--accessToken`), and CheatBreaker's account list switches between the
//! launcher's accounts with Yggdrasil (`YggdrasilUserAuthentication.logIn`).
//! Mojang has since shut Yggdrasil down along with Mojang accounts; a
//! Minecraft account is a Microsoft account now. So the port signs in the
//! way the launcher does: Microsoft's OAuth device code flow with the
//! launcher's public client id, then Xbox Live, XSTS and the Minecraft
//! services, which give the access token and the profile.

use crate::http::{Client, Response};
use serde_json::{Value, json};

/// The Minecraft launcher's public client id (the Java Edition title).
pub const CLIENT_ID: &str = "00000000402b5328";
/// The scope its Xbox Live sign-in asks for.
pub const SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";

const DEVICE_CODE_URL: &str = "https://login.live.com/oauth20_connect.srf";
const TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";
const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
/// `YggdrasilMinecraftSessionService.JOIN_URL`.
const JOIN_URL: &str = "https://sessionserver.mojang.com/session/minecraft/join";

/// Why a sign-in step failed, in words for the sign-in screen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    /// The service could not be reached.
    #[error("Could not reach {service}: {reason}")]
    Network {
        service: &'static str,
        reason: String,
    },
    /// The service answered with a refusal.
    #[error("{0}")]
    Refused(String),
}

fn network(service: &'static str) -> impl Fn(std::io::Error) -> AuthError {
    move |e| AuthError::Network {
        service,
        reason: e.to_string(),
    }
}

/// A refusal in the service's own words when it gave some.
fn refused(what: &str, r: &Response) -> AuthError {
    let v = r.json();
    let detail = ["error_description", "errorMessage", "message", "error"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP {}", r.status));
    AuthError::Refused(format!("{what} failed: {detail}"))
}

fn text(v: &Value, key: &str, what: &str) -> Result<String, AuthError> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AuthError::Refused(format!("{what}: the answer has no {key}")))
}

/// A code the player enters at Microsoft's sign-in page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode {
    pub user_code: String,
    pub device_code: String,
    /// Where to enter it.
    pub verification_uri: String,
    /// Seconds to wait between polls.
    pub interval: u64,
    /// When the code stops working (ms since the epoch).
    pub expires_at: i64,
}

/// Microsoft's tokens: the access token for Xbox Live and the refresh
/// token that gets new ones.
#[derive(Clone, PartialEq, Eq)]
pub struct MsaTokens {
    pub access_token: String,
    pub refresh_token: String,
}

impl std::fmt::Debug for MsaTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MsaTokens { .. }")
    }
}

/// What polling the device code found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// The player has not finished signing in.
    Pending,
    /// Polling too often: wait longer.
    SlowDown,
    Done(MsaTokens),
}

/// Ask Microsoft for a device code.
pub fn request_device_code(http: &Client, now_ms: i64) -> Result<DeviceCode, AuthError> {
    let r = http
        .post_form(
            DEVICE_CODE_URL,
            &[
                ("client_id", CLIENT_ID),
                ("scope", SCOPE),
                ("response_type", "device_code"),
            ],
        )
        .map_err(network("login.live.com"))?;
    parse_device_code(&r, now_ms)
}

fn parse_device_code(r: &Response, now_ms: i64) -> Result<DeviceCode, AuthError> {
    if !r.is_success() {
        return Err(refused("Requesting a sign-in code", r));
    }
    let v = r.json();
    let what = "Requesting a sign-in code";
    Ok(DeviceCode {
        user_code: text(&v, "user_code", what)?,
        device_code: text(&v, "device_code", what)?,
        verification_uri: text(&v, "verification_uri", what)?,
        interval: v
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1),
        expires_at: now_ms + v.get("expires_in").and_then(Value::as_i64).unwrap_or(900) * 1000,
    })
}

/// Ask whether the player has signed in with the code.
pub fn poll_device_code(http: &Client, code: &DeviceCode) -> Result<Poll, AuthError> {
    let r = http
        .post_form(
            TOKEN_URL,
            &[
                ("client_id", CLIENT_ID),
                ("device_code", &code.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .map_err(network("login.live.com"))?;
    parse_poll(&r)
}

fn parse_poll(r: &Response) -> Result<Poll, AuthError> {
    let v = r.json();
    match v.get("error").and_then(Value::as_str) {
        Some("authorization_pending") => Ok(Poll::Pending),
        Some("slow_down") => Ok(Poll::SlowDown),
        Some("expired_token") => Err(AuthError::Refused(
            "The code expired before the sign-in finished.".into(),
        )),
        Some("authorization_declined") => {
            Err(AuthError::Refused("The sign-in was declined.".into()))
        }
        Some(_) => Err(refused("Signing in", r)),
        None if r.is_success() => Ok(Poll::Done(msa_tokens(&v)?)),
        None => Err(refused("Signing in", r)),
    }
}

fn msa_tokens(v: &Value) -> Result<MsaTokens, AuthError> {
    Ok(MsaTokens {
        access_token: text(v, "access_token", "Signing in")?,
        refresh_token: text(v, "refresh_token", "Signing in")?,
    })
}

/// New Microsoft tokens from a refresh token.
pub fn refresh(http: &Client, refresh_token: &str) -> Result<MsaTokens, AuthError> {
    let r = http
        .post_form(
            TOKEN_URL,
            &[
                ("client_id", CLIENT_ID),
                ("scope", SCOPE),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ],
        )
        .map_err(network("login.live.com"))?;
    if !r.is_success() {
        return Err(refused("Renewing the Microsoft sign-in", &r));
    }
    msa_tokens(&r.json())
}

/// An Xbox Live or XSTS token and the user hash it goes with.
#[derive(Clone, PartialEq, Eq)]
struct XboxToken {
    token: String,
    user_hash: String,
}

fn xbox_token(r: &Response, what: &str) -> Result<XboxToken, AuthError> {
    let v = r.json();
    let user_hash = v
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| AuthError::Refused(format!("{what}: the answer has no user hash")))?;
    Ok(XboxToken {
        token: text(&v, "Token", what)?,
        user_hash,
    })
}

/// Xbox Live's user token for a Microsoft access token. Tokens from the
/// live.com flow are sent as `t=`; ones from Azure's as `d=`.
fn xbox_live(http: &Client, msa_access: &str) -> Result<XboxToken, AuthError> {
    let mut last = None;
    for prefix in ["t=", "d="] {
        let body = json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("{prefix}{msa_access}"),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        });
        let r = http
            .post_json(XBL_URL, &[("x-xbl-contract-version", "1")], &body)
            .map_err(network("Xbox Live"))?;
        if r.is_success() {
            return xbox_token(&r, "Signing in to Xbox Live");
        }
        last = Some(r);
    }
    Err(refused("Signing in to Xbox Live", &last.expect("tried")))
}

/// What XSTS's `XErr` codes mean.
fn xsts_error(code: u64) -> String {
    match code {
        2148916227 => "This Xbox account is banned.".into(),
        2148916233 => "This Microsoft account has no Xbox profile. Sign in once at \
                       xbox.com to create one, then try again."
            .into(),
        2148916235 => "Xbox Live is not available in this account's country.".into(),
        2148916236 | 2148916237 => {
            "This account needs adult verification on the Xbox site first.".into()
        }
        2148916238 => "This is a child account: an adult must add it to a Microsoft \
                       family before it can sign in."
            .into(),
        other => format!("Xbox Live refused the sign-in (XErr {other})."),
    }
}

/// The XSTS token for the Minecraft services.
fn xsts(http: &Client, xbl: &XboxToken) -> Result<XboxToken, AuthError> {
    let body = json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl.token],
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT",
    });
    let r = http
        .post_json(XSTS_URL, &[("x-xbl-contract-version", "1")], &body)
        .map_err(network("Xbox Live"))?;
    if !r.is_success() {
        if let Some(code) = r.json().get("XErr").and_then(Value::as_u64) {
            return Err(AuthError::Refused(xsts_error(code)));
        }
        return Err(refused("Authorizing with Xbox Live", &r));
    }
    xbox_token(&r, "Authorizing with Xbox Live")
}

/// The Minecraft access token and when it expires (ms since the epoch).
#[derive(Clone, PartialEq, Eq)]
pub struct MinecraftToken {
    pub access_token: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for MinecraftToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MinecraftToken {{ expires_at: {} }}", self.expires_at)
    }
}

fn minecraft_login(
    http: &Client,
    xsts: &XboxToken,
    now_ms: i64,
) -> Result<MinecraftToken, AuthError> {
    let body = json!({
        "identityToken": format!("XBL3.0 x={};{}", xsts.user_hash, xsts.token),
    });
    let r = http
        .post_json(LOGIN_URL, &[], &body)
        .map_err(network("the Minecraft services"))?;
    if r.status == 429 {
        return Err(AuthError::Refused(
            "Too many sign-ins: wait a minute and try again.".into(),
        ));
    }
    if !r.is_success() {
        return Err(refused("Signing in to Minecraft", &r));
    }
    let v = r.json();
    Ok(MinecraftToken {
        access_token: text(&v, "access_token", "Signing in to Minecraft")?,
        expires_at: now_ms
            + v.get("expires_in")
                .and_then(Value::as_i64)
                .unwrap_or(86_400)
                * 1000,
    })
}

/// A Minecraft profile: the player's UUID (without dashes) and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// The profile the access token belongs to.
pub fn profile(http: &Client, access_token: &str) -> Result<Profile, AuthError> {
    let bearer = format!("Bearer {access_token}");
    let r = http
        .get(PROFILE_URL, &[("Authorization", &bearer)])
        .map_err(network("the Minecraft services"))?;
    if r.status == 404 {
        return Err(AuthError::Refused(
            "This Microsoft account does not own Minecraft: Java Edition.".into(),
        ));
    }
    if !r.is_success() {
        return Err(refused("Reading the Minecraft profile", &r));
    }
    let v = r.json();
    Ok(Profile {
        id: text(&v, "id", "Reading the Minecraft profile")?.replace('-', ""),
        name: text(&v, "name", "Reading the Minecraft profile")?,
    })
}

/// A finished sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub msa: MsaTokens,
    pub minecraft: MinecraftToken,
    pub profile: Profile,
}

/// Which step [`sign_in`] is on, for the screen to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    XboxLive,
    Minecraft,
    Profile,
}

/// From Microsoft's tokens to a Minecraft session: Xbox Live, XSTS, the
/// Minecraft login and the profile.
pub fn sign_in(
    http: &Client,
    msa: MsaTokens,
    now_ms: i64,
    mut step: impl FnMut(Step),
) -> Result<SignedIn, AuthError> {
    step(Step::XboxLive);
    let xbl = xbox_live(http, &msa.access_token)?;
    let xsts = xsts(http, &xbl)?;
    step(Step::Minecraft);
    let minecraft = minecraft_login(http, &xsts, now_ms)?;
    step(Step::Profile);
    let profile = profile(http, &minecraft.access_token)?;
    Ok(SignedIn {
        msa,
        minecraft,
        profile,
    })
}

/// Why `joinServer` failed, as authlib's exceptions tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinError {
    /// `AuthenticationUnavailableException`: the service could not be
    /// reached or did not answer in JSON.
    Unavailable,
    /// `InvalidCredentialsException`: a `ForbiddenOperationException` (or
    /// a `UserMigratedException`).
    InvalidCredentials,
    /// Any other `AuthenticationException`, with its message.
    Other(String),
}

/// `YggdrasilMinecraftSessionService.joinServer(profile, token, serverId)`:
/// tell the session service this session is joining the server whose
/// hash is `server_id`. `profile_id` is the UUID without dashes, absent
/// for an offline session's name.
pub fn join_server(
    http: &Client,
    access_token: Option<&str>,
    profile_id: Option<&str>,
    server_id: &str,
) -> Result<(), JoinError> {
    // `JoinMinecraftServerRequest`; Gson leaves out null fields.
    let mut request = serde_json::Map::new();
    if let Some(t) = access_token {
        request.insert("accessToken".into(), t.into());
    }
    if let Some(id) = profile_id {
        request.insert("selectedProfile".into(), id.into());
    }
    request.insert("serverId".into(), server_id.into());
    let r = http
        .post_json(JOIN_URL, &[], &Value::Object(request))
        .map_err(|_| JoinError::Unavailable)?;
    join_result(&r)
}

/// `HttpAuthenticationService.makeRequest`'s reading of the answer.
fn join_result(r: &Response) -> Result<(), JoinError> {
    let body = r.body.trim();
    // Gson reads an empty answer as null: nothing went wrong.
    if body.is_empty() {
        return Ok(());
    }
    let v: Value = serde_json::from_str(body).map_err(|_| JoinError::Unavailable)?;
    if !v.is_object() {
        return Err(JoinError::Unavailable);
    }
    let error = v.get("error").and_then(Value::as_str).unwrap_or("");
    if error.trim().is_empty() {
        return Ok(());
    }
    if v.get("cause").and_then(Value::as_str) == Some("UserMigratedException")
        || error == "ForbiddenOperationException"
    {
        return Err(JoinError::InvalidCredentials);
    }
    Err(JoinError::Other(
        v.get("errorMessage")
            .and_then(Value::as_str)
            .unwrap_or("null")
            .to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: u16, body: &str) -> Response {
        Response {
            status,
            body: body.into(),
        }
    }

    #[test]
    fn device_codes_parse_with_their_expiry() {
        let r = response(
            200,
            r#"{"user_code":"AB12CD34","device_code":"DAQABAAEAAA","verification_uri":"https://www.microsoft.com/link","expires_in":900,"interval":5,"message":"..."}"#,
        );
        assert_eq!(
            parse_device_code(&r, 1_000).unwrap(),
            DeviceCode {
                user_code: "AB12CD34".into(),
                device_code: "DAQABAAEAAA".into(),
                verification_uri: "https://www.microsoft.com/link".into(),
                interval: 5,
                expires_at: 901_000,
            }
        );
        let r = response(
            400,
            r#"{"error":"invalid_scope","error_description":"The provided value for the input parameter 'scope' is not valid."}"#,
        );
        assert_eq!(
            parse_device_code(&r, 0),
            Err(AuthError::Refused(
                "Requesting a sign-in code failed: The provided value for the input parameter 'scope' is not valid.".into()
            ))
        );
    }

    #[test]
    fn polls_wait_until_the_tokens_arrive() {
        assert_eq!(
            parse_poll(&response(400, r#"{"error":"authorization_pending"}"#)),
            Ok(Poll::Pending)
        );
        assert_eq!(
            parse_poll(&response(400, r#"{"error":"slow_down"}"#)),
            Ok(Poll::SlowDown)
        );
        assert!(parse_poll(&response(400, r#"{"error":"expired_token"}"#)).is_err());
        assert_eq!(
            parse_poll(&response(
                200,
                r#"{"token_type":"bearer","expires_in":86400,"access_token":"EwA","refresh_token":"M.C1","user_id":"x"}"#
            )),
            Ok(Poll::Done(MsaTokens {
                access_token: "EwA".into(),
                refresh_token: "M.C1".into(),
            }))
        );
    }

    #[test]
    fn xbox_answers_give_the_token_and_user_hash() {
        let r = response(
            200,
            r#"{"IssueInstant":"2026-11-16T00:00:00Z","NotAfter":"2026-11-30T00:00:00Z","Token":"eyJ","DisplayClaims":{"xui":[{"uhs":"1234567890"}]}}"#,
        );
        let t = xbox_token(&r, "x").unwrap();
        assert_eq!(
            (t.token.as_str(), t.user_hash.as_str()),
            ("eyJ", "1234567890")
        );
        assert!(xbox_token(&response(200, r#"{"Token":"eyJ"}"#), "x").is_err());
        assert_eq!(
            xsts_error(2148916233),
            "This Microsoft account has no Xbox profile. Sign in once at xbox.com to create one, then try again."
        );
    }

    /// authlib's exceptions for the session service's answers.
    #[test]
    fn join_answers_map_like_authlib() {
        assert_eq!(join_result(&response(204, "")), Ok(()));
        assert_eq!(
            join_result(&response(
                403,
                r#"{"error":"ForbiddenOperationException","errorMessage":"Invalid token"}"#
            )),
            Err(JoinError::InvalidCredentials)
        );
        assert_eq!(
            join_result(&response(
                403,
                r#"{"error":"InsufficientPrivilegesException","errorMessage":"Multiplayer is disabled."}"#
            )),
            Err(JoinError::Other("Multiplayer is disabled.".into()))
        );
        assert_eq!(
            join_result(&response(
                403,
                r#"{"error":"X","cause":"UserMigratedException","errorMessage":"m"}"#
            )),
            Err(JoinError::InvalidCredentials)
        );
        assert_eq!(
            join_result(&response(503, "<html>down</html>")),
            Err(JoinError::Unavailable)
        );
        assert_eq!(join_result(&response(200, "{}")), Ok(()));
    }
}
