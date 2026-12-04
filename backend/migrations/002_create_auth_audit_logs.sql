-- Auth Audit Logs table (enhanced audit logging for authentication events)
CREATE TABLE IF NOT EXISTS auth_audit_logs (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    user_id VARCHAR(255),
    action VARCHAR(50) NOT NULL, -- LOGIN, LOGOUT, REGISTER, CREATE_FACT, etc.
    resource VARCHAR(255), -- Resource affected (fact_id, kb_id, etc.)
    result VARCHAR(20) NOT NULL, -- SUCCESS, FAILURE, PARTIAL_SUCCESS
    ip_address VARCHAR(45), -- IPv4 or IPv6 address
    details JSONB, -- Additional context as JSON
    timestamp TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Create indexes for fast queries
CREATE INDEX idx_auth_audit_user_id ON auth_audit_logs(user_id);
CREATE INDEX idx_auth_audit_action ON auth_audit_logs(action);
CREATE INDEX idx_auth_audit_timestamp ON auth_audit_logs(timestamp);
CREATE INDEX idx_auth_audit_result ON auth_audit_logs(result);
CREATE INDEX idx_auth_audit_user_timestamp ON auth_audit_logs(user_id, timestamp);
CREATE INDEX idx_auth_audit_action_timestamp ON auth_audit_logs(action, timestamp);

-- Create a trigger to automatically clean up old audit logs (older than 90 days)
-- This runs once a day
CREATE OR REPLACE FUNCTION cleanup_old_audit_logs()
RETURNS void AS $$
BEGIN
    DELETE FROM auth_audit_logs
    WHERE timestamp < CURRENT_TIMESTAMP - INTERVAL '90 days';
END;
$$ LANGUAGE plpgsql;

-- Table for token metadata (for enhanced tracking)
CREATE TABLE IF NOT EXISTS token_metadata (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    token_hash VARCHAR(64) NOT NULL UNIQUE, -- SHA256 hash of token
    user_id VARCHAR(255) NOT NULL,
    issued_at TIMESTAMP WITH TIME ZONE NOT NULL,
    expires_at TIMESTAMP WITH TIME ZONE NOT NULL,
    revoked_at TIMESTAMP WITH TIME ZONE, -- NULL if not revoked
    revocation_reason VARCHAR(255),
    ip_address VARCHAR(45),
    user_agent TEXT,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Create indexes for token metadata
CREATE INDEX idx_token_user_id ON token_metadata(user_id);
CREATE INDEX idx_token_hash ON token_metadata(token_hash);
CREATE INDEX idx_token_expires_at ON token_metadata(expires_at);
CREATE INDEX idx_token_revoked_at ON token_metadata(revoked_at);
