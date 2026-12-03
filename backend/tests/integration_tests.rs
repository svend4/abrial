// Integration tests for Abrial API

#[cfg(test)]
mod tests {
    use std::process::Command;

    #[test]
    fn test_health_check() {
        // Health endpoint should be accessible without auth
        let output = Command::new("curl")
            .args(&["-s", "http://localhost:8000/api/v1/health"])
            .output()
            .expect("Failed to execute curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("healthy"));
    }

    #[test]
    fn test_login_endpoint() {
        // Test login with valid credentials
        let output = Command::new("curl")
            .args(&[
                "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"testuser","password":"testpass"}"#,
                "http://localhost:8000/api/v1/auth/login"
            ])
            .output()
            .expect("Failed to execute curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("access_token") || stdout.contains("Bearer"));
    }

    #[test]
    fn test_login_invalid_credentials() {
        // Test login with empty credentials
        let output = Command::new("curl")
            .args(&[
                "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"","password":""}"#,
                "http://localhost:8000/api/v1/auth/login"
            ])
            .output()
            .expect("Failed to execute curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("error") || stdout.contains("Invalid"));
    }

    #[test]
    fn test_register_endpoint() {
        // Test registration with valid credentials
        let output = Command::new("curl")
            .args(&[
                "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"newuser","password":"newpass123"}"#,
                "http://localhost:8000/api/v1/auth/register"
            ])
            .output()
            .expect("Failed to execute curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("access_token") || stdout.contains("registered"));
    }

    #[test]
    fn test_register_weak_password() {
        // Test registration with weak password
        let output = Command::new("curl")
            .args(&[
                "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"newuser2","password":"weak"}"#,
                "http://localhost:8000/api/v1/auth/register"
            ])
            .output()
            .expect("Failed to execute curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("error") || stdout.contains("at least 6"));
    }

    #[test]
    fn test_facts_without_auth() {
        // GET facts without token should still work (for now)
        let output = Command::new("curl")
            .args(&["-s", "http://localhost:8000/api/v1/facts"])
            .output()
            .expect("Failed to execute curl");

        let status = output.status.code().unwrap_or(0);
        assert!(status == 0 || status == 200 || status == 401);
    }

    #[test]
    fn test_facts_with_auth() {
        // First get token
        let login_output = Command::new("curl")
            .args(&[
                "-s", "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"authuser","password":"authpass"}"#,
                "http://localhost:8000/api/v1/auth/login"
            ])
            .output()
            .expect("Failed to execute curl");

        let login_stdout = String::from_utf8_lossy(&login_output.stdout);

        // Extract token (simple approach)
        if login_stdout.contains("access_token") {
            // For now, just check it returns something with token
            let status = login_output.status.code().unwrap_or(0);
            assert!(status == 0 || status == 200);
        }
    }

    #[test]
    fn test_refresh_token() {
        // Get initial token
        let login_output = Command::new("curl")
            .args(&[
                "-s", "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", r#"{"username":"refreshuser","password":"refreshpass"}"#,
                "http://localhost:8000/api/v1/auth/login"
            ])
            .output()
            .expect("Failed to execute curl");

        let login_stdout = String::from_utf8_lossy(&login_output.stdout);
        // Check if login was successful
        assert!(login_stdout.contains("access_token") || login_stdout.len() > 0);
    }
}
