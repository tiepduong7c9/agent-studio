'use strict';

// Fetches Claude account + subscription-usage details out-of-band (the ACP
// adapter forwards per-turn context usage, but not the account's rate-limit
// windows). Runs on the engine host — local or an SSH remote — which is where
// the Claude credentials live, so each host reports its own account's limits.
// Ported from ccremote's agentnode/src/usage.js.
//
//  - Account : `claude auth status --json`
//  - Usage   : GET https://api.anthropic.com/api/oauth/usage with the OAuth
//              access token from ~/.claude/.credentials.json
//
// Both honour the given env's CLAUDE_CONFIG_DIR, so a caller can ask about one
// of the host's other Claude accounts (accounts.ts) instead of its own login.

const { execFile } = require('child_process');
const { readOAuthToken } = require('./claude-auth.cjs');

function getAccount(env) {
  return new Promise((resolve) => {
    execFile('claude', ['auth', 'status', '--json'], { timeout: 10000, env }, (err, stdout) => {
      if (err) return resolve(null);
      try { resolve(JSON.parse(stdout)); } catch (_) { resolve(null); }
    });
  });
}

async function getUsage(env) {
  try {
    const token = readOAuthToken(env);
    if (!token) return null;
    const res = await fetch('https://api.anthropic.com/api/oauth/usage', {
      headers: {
        Authorization: `Bearer ${token}`,
        'anthropic-beta': 'oauth-2025-04-20',
        'User-Agent': 'claude-cli',
      },
    });
    if (!res.ok) return null;
    return await res.json();
  } catch (_) {
    return null;
  }
}

async function getUsageDetail(env = process.env) {
  const [account, usage] = await Promise.all([getAccount(env), getUsage(env)]);
  return { account, usage };
}

module.exports = { getUsageDetail };
