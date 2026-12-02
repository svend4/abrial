use crate::errors::Error;
use serde::Deserialize;

#[derive(Deserialize, Default)]
pub struct Page {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

impl Page {
    pub fn bounds(&self) -> Result<(i64, i64), Error> {
        let limit = self.limit.unwrap_or(100);
        let offset = self.offset.unwrap_or(0);
        if !(1..=100).contains(&limit) || offset < 0 {
            return Err(Error::BadRequest(
                "limit must be 1..100 and offset must be nonnegative",
            ));
        }
        Ok((limit, offset))
    }
}

pub fn validate_label(text: &str) -> Result<&str, Error> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 255 {
        Err(Error::BadRequest(
            "Name, entity and property must have 1..255 characters",
        ))
    } else {
        Ok(text)
    }
}

pub fn validate_confidence(value: f64) -> Result<f64, Error> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(Error::BadRequest("confidence must be between 0 and 1"))
    }
}
