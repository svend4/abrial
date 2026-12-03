use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub user_id: String,
    pub exp: i64,
}

#[derive(Clone)]
pub struct JwtManager {
    secret: String,
}

impl JwtManager {
    pub fn new(secret: String) -> Self {
        Self { secret }
    }

    pub fn generate_token(&self, user_id: String, exp_hours: i64) -> Result<String, String> {
        let exp = chrono::Utc::now().timestamp() + (exp_hours * 3600);
        let claims = Claims { user_id, exp };
        encode(&Header::default(), &claims, &EncodingKey::from_secret(self.secret.as_ref()))
            .map_err(|e| e.to_string())
    }

    pub fn validate_token(&self, token: &str) -> Result<Claims, String> {
        decode(&token, &DecodingKey::from_secret(self.secret.as_ref()), &Validation::default())
            .map(|d| d.claims)
            .map_err(|e| e.to_string())
    }
}
