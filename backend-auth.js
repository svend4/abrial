const crypto = require('crypto');

const SECRET = process.env.JWT_SECRET || 'phase-3-dev-secret-change-in-production-2026';

// In-memory user database (use real DB in production)
const users = {
  'admin@abrial.dev': {
    id: 'user-001',
    email: 'admin@abrial.dev',
    password: 'admin123',
    roles: ['admin', 'editor', 'viewer']
  },
  'editor@abrial.dev': {
    id: 'user-002',
    email: 'editor@abrial.dev',
    password: 'editor123',
    roles: ['editor', 'viewer']
  },
  'viewer@abrial.dev': {
    id: 'user-003',
    email: 'viewer@abrial.dev',
    password: 'viewer123',
    roles: ['viewer']
  }
};

// Simple JWT implementation
function base64url(buf) {
  return buf.toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=/g, '');
}

function createJWT(payload) {
  const header = Buffer.from(JSON.stringify({ alg: 'HS256', typ: 'JWT' }));
  const body = Buffer.from(JSON.stringify(payload));
  const headerEncoded = base64url(header);
  const bodyEncoded = base64url(body);

  const signatureInput = `${headerEncoded}.${bodyEncoded}`;
  const signature = crypto
    .createHmac('sha256', SECRET)
    .update(signatureInput)
    .digest();

  const signatureEncoded = base64url(signature);
  return `${signatureInput}.${signatureEncoded}`;
}

function verifyJWT(token) {
  try {
    const parts = token.split('.');
    if (parts.length !== 3) return null;

    const [headerEncoded, bodyEncoded, signatureEncoded] = parts;
    const signatureInput = `${headerEncoded}.${bodyEncoded}`;

    const expectedSignature = crypto
      .createHmac('sha256', SECRET)
      .update(signatureInput)
      .digest();

    const expectedSignatureEncoded = base64url(expectedSignature);

    if (signatureEncoded !== expectedSignatureEncoded) {
      return null;
    }

    const bodyBuffer = Buffer.from(bodyEncoded + '==', 'base64');
    const payload = JSON.parse(bodyBuffer.toString());

    if (payload.exp && payload.exp < Date.now() / 1000) {
      return null;
    }

    return payload;
  } catch (err) {
    return null;
  }
}

function handleLogin(res, body) {
  try {
    const { email, password } = JSON.parse(body);

    if (!email || !password) {
      return sendJSON(res, 400, { error: 'Email and password required' });
    }

    const user = users[email];
    if (!user || user.password !== password) {
      return sendJSON(res, 401, { error: 'Invalid credentials' });
    }

    const expiresAt = Math.floor(Date.now() / 1000) + 86400; // 24 hours
    const token = createJWT({
      id: user.id,
      email: user.email,
      roles: user.roles,
      exp: expiresAt
    });

    return sendJSON(res, 200, {
      token,
      user: { id: user.id, email: user.email, roles: user.roles },
      expiresAt
    });
  } catch (err) {
    return sendJSON(res, 400, { error: 'Invalid request' });
  }
}

function handleLogout(res) {
  return sendJSON(res, 200, { message: 'Logged out successfully' });
}

function handleRefresh(res, token) {
  const decoded = verifyJWT(token);
  if (!decoded) {
    return sendJSON(res, 401, { error: 'Invalid or expired token' });
  }

  const expiresAt = Math.floor(Date.now() / 1000) + 86400;
  const newToken = createJWT({
    id: decoded.id,
    email: decoded.email,
    roles: decoded.roles,
    exp: expiresAt
  });

  return sendJSON(res, 200, { token: newToken, expiresAt });
}

function extractToken(req) {
  const authHeader = req.headers.authorization;
  if (!authHeader || !authHeader.startsWith('Bearer ')) {
    return null;
  }
  return authHeader.substring(7);
}

function verifyToken(req) {
  const token = extractToken(req);
  if (!token) {
    return null;
  }
  return verifyJWT(token);
}

function checkRole(requiredRole) {
  return (user) => user && user.roles && user.roles.includes(requiredRole);
}

function sendJSON(res, status, data) {
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(data));
  return true;
}

module.exports = {
  handleLogin,
  handleLogout,
  handleRefresh,
  verifyToken,
  checkRole,
  sendJSON,
  users,
  SECRET
};
