use actix_web::{
    dev::{forward_ready, Service, ServiceRequest, ServiceResponse, Transform},
    Error, HttpMessage, HttpResponse,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use futures::future::LocalBoxFuture;

/// Configuration for rate limiting
#[derive(Clone, Debug)]
pub struct RateLimitConfig {
    /// Requests per minute per IP
    pub ip_requests_per_minute: u32,
    /// Requests per hour per authenticated user
    pub user_requests_per_hour: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        RateLimitConfig {
            ip_requests_per_minute: 100,
            user_requests_per_hour: 1000,
        }
    }
}

/// Entry in the rate limit tracker
#[derive(Clone, Debug)]
struct RateLimitEntry {
    /// Timestamps of requests
    request_times: Vec<SystemTime>,
    /// Window start time
    window_start: SystemTime,
}

impl RateLimitEntry {
    fn new() -> Self {
        RateLimitEntry {
            request_times: Vec::new(),
            window_start: SystemTime::now(),
        }
    }

    /// Clean up old entries outside the window
    fn cleanup(&mut self, window: Duration) {
        let now = SystemTime::now();
        let cutoff = now - window;

        self.request_times.retain(|time| *time > cutoff);

        // Reset window if it's too old
        if now.duration_since(self.window_start).unwrap_or(Duration::from_secs(0)) > window {
            self.window_start = now;
            self.request_times.clear();
        }
    }

    /// Add a request and check if we're under limit
    fn add_request(&mut self, limit: u32, window: Duration) -> bool {
        self.cleanup(window);

        if self.request_times.len() >= limit as usize {
            false
        } else {
            self.request_times.push(SystemTime::now());
            true
        }
    }
}

/// In-memory rate limiter for per-IP and per-user limits
#[derive(Clone)]
pub struct RateLimiter {
    /// IP-based rate limit tracking
    ip_limits: Arc<Mutex<HashMap<String, RateLimitEntry>>>,
    /// User-based rate limit tracking (by user_id)
    user_limits: Arc<Mutex<HashMap<String, RateLimitEntry>>>,
    /// Configuration
    config: RateLimitConfig,
}

impl RateLimiter {
    pub fn new(config: RateLimitConfig) -> Self {
        RateLimiter {
            ip_limits: Arc::new(Mutex::new(HashMap::new())),
            user_limits: Arc::new(Mutex::new(HashMap::new())),
            config,
        }
    }

    /// Check IP-based rate limit (per minute)
    fn check_ip_limit(&self, ip: &str) -> Result<(), String> {
        let mut limits = self
            .ip_limits
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;

        let entry = limits
            .entry(ip.to_string())
            .or_insert_with(RateLimitEntry::new);

        if entry.add_request(
            self.config.ip_requests_per_minute,
            Duration::from_secs(60),
        ) {
            Ok(())
        } else {
            Err(format!(
                "Rate limit exceeded: {} requests per minute",
                self.config.ip_requests_per_minute
            ))
        }
    }

    /// Check user-based rate limit (per hour)
    fn check_user_limit(&self, user_id: &str) -> Result<(), String> {
        let mut limits = self
            .user_limits
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;

        let entry = limits
            .entry(user_id.to_string())
            .or_insert_with(RateLimitEntry::new);

        if entry.add_request(
            self.config.user_requests_per_hour,
            Duration::from_secs(3600),
        ) {
            Ok(())
        } else {
            Err(format!(
                "Rate limit exceeded: {} requests per hour",
                self.config.user_requests_per_hour
            ))
        }
    }

    /// Get remaining requests for IP
    #[allow(dead_code)]
    pub fn get_ip_remaining(&self, ip: &str) -> Option<u32> {
        self.ip_limits
            .lock()
            .ok()
            .and_then(|limits| {
                limits.get(ip).map(|entry| {
                    self.config.ip_requests_per_minute - entry.request_times.len() as u32
                })
            })
    }

    /// Get remaining requests for user
    #[allow(dead_code)]
    pub fn get_user_remaining(&self, user_id: &str) -> Option<u32> {
        self.user_limits
            .lock()
            .ok()
            .and_then(|limits| {
                limits.get(user_id).map(|entry| {
                    self.config.user_requests_per_hour - entry.request_times.len() as u32
                })
            })
    }

    /// Clear all limits (useful for testing)
    #[allow(dead_code)]
    pub fn clear(&self) {
        if let Ok(mut limits) = self.ip_limits.lock() {
            limits.clear();
        }
        if let Ok(mut limits) = self.user_limits.lock() {
            limits.clear();
        }
    }
}

impl Transform<RateLimitService, ServiceRequest> for RateLimiter {
    type Response = ServiceResponse;
    type Error = Error;
    type InitError = ();
    type Transform = RateLimitService;
    type Future = std::future::Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, _service: RateLimitService) -> Self::Future {
        std::future::ready(Ok(_service.clone()))
    }
}

#[derive(Clone)]
pub struct RateLimitService;

impl<S> Service<ServiceRequest> for RateLimitService {
    type Response = ServiceResponse;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(req);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        Box::pin(async move { Ok(req.into_response(HttpResponse::Ok().finish())) })
    }
}

pub struct RateLimitMiddleware {
    limiter: RateLimiter,
}

impl RateLimitMiddleware {
    pub fn new(limiter: RateLimiter) -> Self {
        RateLimitMiddleware { limiter }
    }
}

impl<S> Transform<S, ServiceRequest> for RateLimitMiddleware
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
    S::Future: 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type InitError = ();
    type Transform = RateLimitMiddlewareService<S>;
    type Future = std::future::Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        std::future::ready(Ok(RateLimitMiddlewareService {
            service,
            limiter: self.limiter.clone(),
        }))
    }
}

pub struct RateLimitMiddlewareService<S> {
    service: S,
    limiter: RateLimiter,
}

impl<S> Service<ServiceRequest> for RateLimitMiddlewareService<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
    S::Future: 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(req);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let limiter = self.limiter.clone();
        let service = self.service.clone();

        Box::pin(async move {
            // Get client IP address
            let ip = req
                .peer_addr()
                .map(|addr: SocketAddr| addr.ip().to_string())
                .unwrap_or_else(|| "unknown".to_string());

            // Check IP-based rate limit
            if let Err(err) = limiter.check_ip_limit(&ip) {
                return Ok(req.into_response(
                    HttpResponse::TooManyRequests().json(serde_json::json!({
                        "code": "RATE_LIMIT_EXCEEDED",
                        "message": err,
                        "retry_after": 60
                    })),
                ));
            }

            // Check user-based rate limit if authenticated
            if let Some(user) = req.extensions().get::<String>().cloned() {
                if let Err(err) = limiter.check_user_limit(&user) {
                    return Ok(req.into_response(
                        HttpResponse::TooManyRequests().json(serde_json::json!({
                            "code": "RATE_LIMIT_EXCEEDED",
                            "message": err,
                            "retry_after": 3600
                        })),
                    ));
                }
            }

            // Call inner service
            service.call(req).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rate_limiter_creation() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 10,
            user_requests_per_hour: 100,
        };
        let _limiter = RateLimiter::new(config);
    }

    #[test]
    fn test_ip_rate_limit() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 3,
            user_requests_per_hour: 100,
        };
        let limiter = RateLimiter::new(config);

        let ip = "127.0.0.1";
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_err());
    }

    #[test]
    fn test_user_rate_limit() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 100,
            user_requests_per_hour: 3,
        };
        let limiter = RateLimiter::new(config);

        let user = "user123";
        assert!(limiter.check_user_limit(user).is_ok());
        assert!(limiter.check_user_limit(user).is_ok());
        assert!(limiter.check_user_limit(user).is_ok());
        assert!(limiter.check_user_limit(user).is_err());
    }

    #[test]
    fn test_limiter_cleanup() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 2,
            user_requests_per_hour: 100,
        };
        let limiter = RateLimiter::new(config);
        let ip = "127.0.0.1";

        // Fill limit
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_err());

        // After cleanup, should be able to add more (in real scenario after window passes)
        // This is a simplified test
    }

    #[test]
    fn test_different_ips() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 2,
            user_requests_per_hour: 100,
        };
        let limiter = RateLimiter::new(config);

        let ip1 = "127.0.0.1";
        let ip2 = "127.0.0.2";

        assert!(limiter.check_ip_limit(ip1).is_ok());
        assert!(limiter.check_ip_limit(ip1).is_ok());
        assert!(limiter.check_ip_limit(ip2).is_ok());
        assert!(limiter.check_ip_limit(ip2).is_ok());

        // Both should be at limit
        assert!(limiter.check_ip_limit(ip1).is_err());
        assert!(limiter.check_ip_limit(ip2).is_err());
    }

    #[test]
    fn test_limiter_clear() {
        let config = RateLimitConfig {
            ip_requests_per_minute: 1,
            user_requests_per_hour: 100,
        };
        let limiter = RateLimiter::new(config);

        let ip = "127.0.0.1";
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_err());

        limiter.clear();

        // After clearing, should work again
        assert!(limiter.check_ip_limit(ip).is_ok());
        assert!(limiter.check_ip_limit(ip).is_err());
    }
}
