import React, { useState } from 'react';
import { useAuth } from '../context/AuthContext';
import './LoginForm.css';

interface LoginFormProps {
  onLoginSuccess?: () => void;
}

export const LoginForm: React.FC<LoginFormProps> = ({ onLoginSuccess }) => {
  const { login, loading, error } = useAuth();
  const [email, setEmail] = useState('admin@abrial.dev');
  const [password, setPassword] = useState('admin123');
  const [localError, setLocalError] = useState('');

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setLocalError('');

    try {
      await login(email, password);
      onLoginSuccess?.();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : 'Login failed');
    }
  };

  return (
    <div className="login-container">
      <div className="login-card">
        <div className="login-header">
          <h2>🔐 Abrial Login</h2>
          <p>Phase 3 Authentication</p>
        </div>

        {(error || localError) && (
          <div className="login-error">
            {error || localError}
          </div>
        )}

        <form onSubmit={handleSubmit}>
          <div className="form-group">
            <label htmlFor="email">Email</label>
            <input
              id="email"
              type="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              placeholder="admin@abrial.dev"
              required
              disabled={loading}
            />
          </div>

          <div className="form-group">
            <label htmlFor="password">Password</label>
            <input
              id="password"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="••••••••"
              required
              disabled={loading}
            />
          </div>

          <button
            type="submit"
            disabled={loading}
            className="login-button"
          >
            {loading ? '⏳ Logging in...' : '🔓 Login'}
          </button>
        </form>

        <div className="test-users">
          <p><strong>Test Users:</strong></p>
          <ul>
            <li>admin@abrial.dev / admin123 (all roles)</li>
            <li>editor@abrial.dev / editor123 (editor+)</li>
            <li>viewer@abrial.dev / viewer123 (viewer)</li>
          </ul>
        </div>
      </div>
    </div>
  );
};
