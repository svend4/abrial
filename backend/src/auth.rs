use actix_web::{dev::Payload, http::header, web, FromRequest, HttpRequest};
use anyhow::{bail, ensure};
use sha2::{Digest, Sha256};
use std::future::{ready, Ready};
use subtle::ConstantTimeEq;

use crate::errors::Error;

#[derive(Default)]
pub struct Keys(Vec<(String, [u8; 32])>);

impl Keys {
    pub fn parse(config: &str) -> anyhow::Result<Self> {
        let mut keys = Vec::new();
        if !config.is_empty() {
            for entry in config.split(',') {
                let Some((user, token)) = entry.split_once(':') else {
                    bail!("ABRIAL_API_KEYS must contain user:token pairs")
                };
                ensure!(
                    !user.is_empty()
                        && user.len() <= 255
                        && user
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b)),
                    "invalid user name in ABRIAL_API_KEYS"
                );
                ensure!(
                    token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic() && b != b':'),
                    "each API token must contain at least 32 printable ASCII characters without ':' or ','"
                );
                let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
                ensure!(
                    !keys.iter().any(|(_, existing)| existing == &hash),
                    "duplicate token in ABRIAL_API_KEYS"
                );
                keys.push((user.to_owned(), hash));
            }
        }
        Ok(Self(keys))
    }

    fn authenticate(&self, token: &str) -> Result<String, Error> {
        let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.0
            .iter()
            .find(|(_, key)| bool::from(key.ct_eq(&hash)))
            .map(|(user, _)| user.clone())
            .ok_or(Error::Unauthorized)
    }
}

pub struct Actor(pub Option<String>);

impl Actor {
    pub fn required(&self) -> Result<&str, Error> {
        self.0.as_deref().ok_or(Error::Unauthorized)
    }
}

impl FromRequest for Actor {
    type Error = Error;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
        let mut headers = req.headers().get_all(header::AUTHORIZATION);
        let Some(value) = headers.next() else {
            return ready(Ok(Self(None)));
        };
        let result = (|| {
            if headers.next().is_some() {
                return Err(Error::Unauthorized);
            }
            let (scheme, token) = value
                .to_str()
                .ok()
                .and_then(|v| v.split_once(' '))
                .ok_or(Error::Unauthorized)?;
            if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
                return Err(Error::Unauthorized);
            }
            let keys = req.app_data::<web::Data<Keys>>().ok_or(Error::Internal)?;
            keys.authenticate(token).map(|who| Self(Some(who)))
        })();
        ready(result)
    }
}
