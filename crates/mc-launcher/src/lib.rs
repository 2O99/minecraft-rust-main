//! The CheatBreaker launcher's library: the files it carries, the game's
//! jar, and installing and starting the client.
//!
//! None of this is part of the Java client. The reference client was
//! started by Mojang's launcher (and CheatBreaker's), which put the game's
//! jar, libraries and asset index in place and passed the session on the
//! command line (`Main`). This launcher does the same for the native client:
//! it carries the client and CheatBreaker's own resources, fetches Mojang's
//! files from Mojang (or copies them from an existing `.minecraft`), signs
//! the player in with the client's Microsoft sign-in and starts the game.

pub mod install;
pub mod payload;
pub mod zip;

/// The SHA-1 of `data`, in lowercase hex (how Mojang names its files).
pub fn sha1_hex(data: &[u8]) -> String {
    let mut sha = mc_protocol::crypt::Sha1::new();
    sha.update(data);
    sha.finish().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha1_is_lowercase_hex() {
        assert_eq!(
            super::sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
}
