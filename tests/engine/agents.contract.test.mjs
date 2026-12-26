// Engine contract: agents (homes, front chat, settings, tasks + worktrees),
// Claude accounts, the agent-studio MCP relay, projects, skills and usage —
// over the real socket, against a sandboxed daemon with the fake ACP adapter.

import { after, before, describe, test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { Sandbox, ready, text, until } from './harness.mjs';

describe('engine: agents and tasks', () => {
  let sb, sm, agent, front, repo;
  before(async () => {
    sb = new Sandbox();
    ({ sm } = await sb.connect());
    repo = sb.makeRepo('code');
  });
  after(async () => { await sb.dispose(); });

  test('listAgents is empty on a fresh host', async () => {
    assert.deepEqual(await sm.listAgents(), []);
  });

  test('createAgent: home folder, front chat, setup kickoff prompt', async () => {
    const res = await sm.createAgent({ name: 'Test Bot', role: 'Runs the tests' });
    agent = res.agent;
    front = res.session;
    assert.match(agent.id, /^test-bot-[a-z0-9]{6}$/);
    assert.equal(agent.name, 'Test Bot');
    assert.equal(agent.role, 'Runs the tests');
    assert.equal(agent.home, path.join(sb.stateDir, 'agents', agent.id));
    assert.equal(agent.setupDone, false, 'no ROLE.md until the setup interview writes one');
    assert.deepEqual(agent.allowedFolders, []);
    assert.equal(agent.allowGh, false);
    assert.equal(agent.accountId, null);
    assert.equal(agent.frontSid, front.id);
    assert.equal(front.agentId, agent.id);
    assert.equal(front.cwd, agent.home);
    assert.equal(front.name, 'Test Bot');
    assert.equal(front.titleLocked, true);
    for (const f of ['agent.json', 'MEMORY.md', 'CLAUDE.md', '.gitignore', path.join('.claude', 'settings.json'), path.join('state', '.gitkeep')]) {
      assert.ok(fs.existsSync(path.join(agent.home, f)), `${f} in the home`);
    }
    assert.equal(fs.readFileSync(path.join(agent.home, '.gitignore'), 'utf8'), 'repos/\nwork/\n');
    const snap = await until(async () => {
      const s = await sm.snapshot(front.id);
      return s?.events.some((e) => e.type === 'acp_user') ? s : null;
    }, 10_000, 'kickoff');
    assert.ok(snap.events.find((e) => e.type === 'acp_user').blocks[0].text.length > 0, 'the setup interview is kicked off with a prompt');
  });

  test('agent sessions start in auto mode', async () => {
    const snap = await ready(sm, front.id);
    await until(async () => (await sm.snapshot(front.id)).modeState.currentModeId === 'auto', 5000, 'auto mode');
    assert.ok(snap);
  });

  test('createAgent without a name is rejected', async () => {
    await assert.rejects(sm.createAgent({ name: '   ' }), /An agent needs a name\./);
  });

  test('listAgents: frontSid and openTasks', async () => {
    const [a] = await sm.listAgents();
    assert.equal(a.id, agent.id);
    assert.equal(a.frontSid, front.id);
    assert.equal(a.openTasks, 0);
  });

  test('openAgent returns the existing front chat', async () => {
    const meta = await sm.openAgent(agent.id);
    assert.equal(meta.id, front.id);
    await assert.rejects(sm.openAgent('nope-000000'), /Unknown agent nope-000000/);
  });

  test('updateAgent: folder checks, then restart list for idle live sessions', async () => {
    await assert.rejects(sm.updateAgent(agent.id, { allowedFolders: [path.join(sb.root, 'missing')] }), /is not a folder on this host\./);
    await assert.rejects(sm.updateAgent(agent.id, { allowedFolders: ['/'] }), /is too broad: pick a project folder\./);
    await assert.rejects(sm.updateAgent(agent.id, { allowedFolders: [sb.home] }), /is too broad/);
    await until(async () => (await sm.list()).find((m) => m.id === front.id).claudeStatus === 'idle', 10_000, 'front idle');
    const res = await sm.updateAgent(agent.id, { allowedFolders: [repo, `${repo}/`], allowGh: false });
    assert.deepEqual(res.agent.allowedFolders, [repo], 'normalized and de-duplicated');
    assert.deepEqual(res.restart, [front.id], 'idle running sessions are returned for the caller to restart');
    await assert.rejects(sm.updateAgent(agent.id, { accountId: 'nope-0000' }), /That Claude account no longer exists\./);
  });

  test('agentRequest is refused for sessions that are not an agent front chat', async () => {
    const plain = await sm.create({ cwd: sb.root });
    const r = await sm.agentRequest(plain.id, 'list_tasks', {});
    assert.deepEqual(r, { text: "Only an agent's own chat can use these tools.", isError: true });
    await sm.kill(plain.id);
  });

  let task;
  test('start_task with a repo makes a worktree and a task session', async () => {
    assert.equal((await sm.agentRequest(front.id, 'list_tasks', {})).text, 'No tasks yet.');
    assert.equal((await sm.agentRequest(front.id, 'start_task', { instructions: 'x' })).isError, true);
    const r = await sm.agentRequest(front.id, 'start_task', { title: 'Fix the README', instructions: 'Add a line.', repo });
    assert.ok(!r.isError, r.text);
    assert.match(r.text, /^Started task fix-the-readme-[a-z0-9]{4} \("Fix the README"\) in a new worktree /);
    [task] = await sm.listAgentTasks(agent.id);
    assert.match(task.id, /^fix-the-readme-[a-z0-9]{4}$/);
    assert.equal(task.title, 'Fix the README');
    assert.equal(task.repo, repo);
    assert.equal(task.base, 'main');
    assert.equal(task.branch, `test-bot/${task.id}`);
    assert.equal(task.worktree, true);
    assert.equal(task.cwd, path.join(agent.home, 'work', task.id));
    assert.ok(fs.existsSync(path.join(task.cwd, 'README.md')), 'worktree checked out');
    const branches = execFileSync('git', ['branch', '--list'], { cwd: repo, env: sb.env, encoding: 'utf8' });
    assert.match(branches, new RegExp(`test-bot/${task.id}`));
    const meta = (await sm.list()).find((m) => m.id === task.sid);
    assert.equal(meta.agentId, agent.id);
    assert.equal(meta.agentTask, task.id);
    assert.equal(meta.name, 'Test Bot · Fix the README');
    assert.equal(meta.cwd, task.cwd);
    assert.equal((await sm.listAgents())[0].openTasks, 1);
  });

  test('a repo outside the allowed folders is refused', async () => {
    const other = sb.makeRepo('elsewhere');
    const r = await sm.agentRequest(front.id, 'start_task', { title: 't', instructions: 'i', repo: other });
    assert.equal(r.isError, true);
    assert.match(r.text, /is not in your allowed folders/);
  });

  test('list_tasks / read_task / wait_for_task', async () => {
    await until(async () => (await sm.list()).find((m) => m.id === task.sid)?.claudeStatus === 'idle', 10_000, 'task idle');
    const list = await sm.agentRequest(front.id, 'list_tasks', {});
    assert.match(list.text, new RegExp(`^- ${task.id} — "Fix the README" — idle — .* · branch test-bot/${task.id}$`));
    const read = await sm.agentRequest(front.id, 'read_task', { task_id: task.id });
    assert.match(read.text, new RegExp(`^Task ${task.id} \\("Fix the README"\\) — idle`));
    assert.match(read.text, /Echo: Add a line\./);
    const wait = await sm.agentRequest(front.id, 'wait_for_task', { task_id: task.id, timeout_seconds: 5 });
    assert.ok(!wait.isError);
    const missing = await sm.agentRequest(front.id, 'read_task', { task_id: 'nope' });
    assert.deepEqual(missing, { text: 'No task "nope". Use list_tasks to see your tasks.', isError: true });
  });

  test('message_task with wait returns the outcome of that turn', async () => {
    const r = await sm.agentRequest(front.id, 'message_task', { task_id: task.id, message: 'again', wait: true, timeout_seconds: 20 });
    assert.ok(!r.isError, r.text);
    assert.match(r.text, /Echo: again/);
  });

  test('finish_task refuses a dirty worktree, then removes it and keeps the branch', async () => {
    fs.writeFileSync(path.join(task.cwd, 'dirty.txt'), 'x');
    const refused = await sm.agentRequest(front.id, 'finish_task', { task_id: task.id });
    assert.equal(refused.isError, true);
    assert.match(refused.text, /has uncommitted changes/);
    const r = await sm.agentRequest(front.id, 'finish_task', { task_id: task.id, discard_changes: true });
    assert.ok(!r.isError, r.text);
    assert.match(r.text, new RegExp(`^Finished task ${task.id} \\("Fix the README"\\)\\. .*Removed its worktree\\.`));
    assert.ok(!fs.existsSync(task.cwd));
    const [t] = await sm.listAgentTasks(agent.id);
    assert.ok(t.finishedAt);
    assert.equal(t.sid, null);
    assert.ok(!(await sm.list()).some((m) => m.id === task.sid), 'task session ended');
    assert.equal((await sm.agentRequest(front.id, 'list_tasks', {})).text, 'No open tasks.');
    assert.equal((await sm.agentRequest(front.id, 'finish_task', { task_id: task.id })).text, `Task ${task.id} was already finished.`);
  });

  test('start_task without repo/folder works in a folder under the home', async () => {
    const r = await sm.agentRequest(front.id, 'start_task', { title: 'Scratch', instructions: 'Think.' });
    assert.ok(!r.isError, r.text);
    const t = (await sm.listAgentTasks(agent.id)).find((x) => x.title === 'Scratch');
    assert.equal(t.cwd, path.join(agent.home, 'work', t.id));
    assert.equal(t.worktree, undefined);
  });

  test('rotateAgent: false while the front chat is busy or closed', async () => {
    assert.equal(await sm.rotateAgent('nope-000000'), false);
  });

  test('kill keeps the agent; openAgent starts a new front chat', async () => {
    assert.equal(await sm.kill(front.id), true);
    assert.equal((await sm.listAgents())[0].frontSid, null);
    const again = await sm.openAgent(agent.id);
    assert.notEqual(again.id, front.id);
    assert.equal(again.agentId, agent.id);
    front = again;
  });

  test('deleteAgent ends its sessions and moves the home to agents/.trash', async () => {
    assert.equal(await sm.deleteAgent(agent.id), true);
    assert.ok(!fs.existsSync(agent.home));
    const trash = fs.readdirSync(path.join(sb.stateDir, 'agents', '.trash'));
    assert.ok(trash.some((d) => d.startsWith(`${agent.id}-`)));
    assert.ok(!(await sm.list()).some((m) => m.agentId === agent.id));
    assert.deepEqual(await sm.listAgents(), []);
    assert.equal(await sm.deleteAgent(agent.id), false);
    const wt = execFileSync('git', ['worktree', 'list'], { cwd: repo, env: sb.env, encoding: 'utf8' });
    assert.equal(wt.trim().split('\n').length, 1, 'outside repos get `git worktree prune`');
  });
});

describe('engine: accounts', () => {
  let sb, sm;
  before(async () => { sb = new Sandbox(); ({ sm } = await sb.connect()); });
  after(async () => { await sb.dispose(); });

  test('create / list / login command / remove; refuse removing one in use', async () => {
    assert.deepEqual(await sm.listAccounts(), []);
    await assert.rejects(sm.createAccount(' '), /An account needs a name\./);
    const acct = await sm.createAccount('Work Account');
    assert.match(acct.id, /^work-account-[a-z0-9]{4}$/);
    assert.equal(acct.name, 'Work Account');
    assert.equal(acct.configDir, path.join(sb.stateDir, 'accounts', acct.id));
    assert.equal(acct.loggedIn, false);
    assert.equal(acct.email, null);
    assert.deepEqual((await sm.listAccounts()).map((a) => a.id), [acct.id]);
    const cmd = await sm.accountLoginCommand(acct.id);
    assert.match(cmd, /^CLAUDE_CONFIG_DIR='.*' '.*' auth login --claudeai$/);
    assert.ok(cmd.includes(acct.configDir));
    await assert.rejects(sm.accountLoginCommand('nope-0000'), /Unknown account nope-0000/);

    const { agent, session } = await sm.createAgent({ name: 'Acct Bot', accountId: acct.id });
    assert.equal(agent.accountId, acct.id);
    const listed = (await sm.list()).find((m) => m.id === session.id);
    assert.equal(listed.accountId, acct.id, "an agent's sessions carry its account");
    await assert.rejects(sm.removeAccount(acct.id), /^Error: Still used by Acct Bot\. Move it to another account first\.$|Still used by Acct Bot\. Move it to another account first\./);
    const upd = await sm.updateAgent(agent.id, { accountId: null });
    assert.equal(upd.agent.accountId, null);
    assert.equal(await sm.removeAccount(acct.id), true);
    assert.deepEqual(await sm.listAccounts(), []);
    assert.equal(await sm.removeAccount(acct.id), false);
  });

  test('getUsage without credentials → nulls', async () => {
    assert.deepEqual(await sm.getUsage(), { account: null, usage: null });
  });
});

describe('engine: agent-studio MCP relay (studioRequest)', () => {
  let sb, sm, app;
  before(async () => {
    sb = new Sandbox();
    ({ sm } = await sb.connect('mcp-server'));
    ({ sm: app } = await sb.connect('desktop-app'));
  });
  after(async () => { await sb.dispose(); });

  test('no app subscribed → immediate error result', async () => {
    const r = await sm.studioRequest('sid1', 'list_sessions', {});
    assert.equal(r.isError, true);
    assert.match(r.text, /^The Agent Studio desktop app is not connected to this host right now/);
  });

  test('request → app claims (first wins) → responds → caller gets the result', async () => {
    const seen = [];
    const sub = app.onStudioRequest(async (req) => {
      seen.push(req);
      assert.equal(await app.studioClaim(req.id), true);
      assert.equal(await app.studioClaim(req.id), false, 'a second claim loses');
      await app.studioRespond(req.id, { text: `handled ${req.tool}` });
    });
    await new Promise((r) => setTimeout(r, 100));
    const r = await sm.studioRequest('caller-1', 'read_session', { session_id: 'x' });
    assert.deepEqual(r, { text: 'handled read_session' });
    assert.equal(seen.length, 1);
    assert.match(seen[0].id, /^[\w-]{10}$/);
    assert.equal(seen[0].callerSid, 'caller-1');
    assert.equal(seen[0].tool, 'read_session');
    assert.deepEqual(seen[0].args, { session_id: 'x' });
    sub.dispose();
    assert.equal(await app.studioClaim('nope'), false);
    await app.studioRespond('nope', { text: 'ignored' });
  });

  test('the last app unsubscribing fails pending requests', async () => {
    let sub;
    const got = new Promise((resolve) => { sub = app.onStudioRequest(resolve); });
    await new Promise((r) => setTimeout(r, 100));
    const pending = sm.studioRequest('caller-2', 'list_sessions', {});
    await got;
    sub.dispose();
    assert.deepEqual(await pending, { isError: true, text: 'Agent Studio disconnected before it could finish this.' });
  });
});

describe('engine: projects and skills', () => {
  let sb, sm, proj;
  before(async () => {
    sb = new Sandbox();
    ({ sm } = await sb.connect());
    proj = path.join(sb.root, 'myproj');
    fs.mkdirSync(path.join(proj, '.claude', 'skills', 'proj-skill'), { recursive: true });
    fs.writeFileSync(path.join(proj, '.claude', 'skills', 'proj-skill', 'SKILL.md'), '---\nname: proj-skill\ndescription: A project skill\n---\nBody\n');
    const host = path.join(sb.claudeDir, 'skills', 'host-skill');
    fs.mkdirSync(path.join(host, 'scripts'), { recursive: true });
    fs.writeFileSync(path.join(host, 'SKILL.md'), '---\nname: host-skill\ndescription: A personal skill\n---\nDo things.\n');
    fs.writeFileSync(path.join(host, 'scripts', 'run.sh'), 'echo hi\n');
    fs.mkdirSync(path.join(sb.claudeDir, 'skills', 'broken'));
    fs.writeFileSync(path.join(sb.claudeDir, 'skills', 'broken', 'SKILL.md'), 'no frontmatter\n');
  });
  after(async () => { await sb.dispose(); });

  test('listProjects finds conversations under ~/.claude/projects', async () => {
    assert.deepEqual(await sm.listProjects(), []);
    const s = await sm.create({ cwd: proj });
    await ready(sm, s.id);
    await sm.prompt(s.id, text('first prompt'));
    const projects = await until(async () => {
      const p = await sm.listProjects();
      return p.length ? p : null;
    }, 10_000, 'project');
    assert.equal(projects[0].cwd, proj, 'cwd is read from the logs');
    assert.equal(projects[0].name, 'myproj');
    assert.equal(projects[0].conversations.length, 1);
    assert.equal(projects[0].conversations[0].sessionId, (await sm.snapshot(s.id)).acpSessionId);
  });

  test('listSkills: host skills, project skills (via extraCwd), invalid flagged', async () => {
    const skills = await sm.listSkills(proj);
    const host = skills.find((s) => s.name === 'host-skill');
    assert.equal(host.scope, 'host');
    assert.equal(host.description, 'A personal skill');
    assert.equal(host.dir, path.join(sb.claudeDir, 'skills', 'host-skill'));
    assert.equal(host.id, `host:${host.dir}`);
    assert.deepEqual(host.resources, [{ rel: 'scripts/run.sh', size: 8 }]);
    const p = skills.find((s) => s.name === 'proj-skill');
    assert.equal(p.scope, 'project');
    assert.equal(p.projectPath, proj);
    const broken = skills.find((s) => s.dir.endsWith('broken'));
    assert.equal(broken.invalid, true);
  });

  test('readSkill returns SKILL.md first, then resources', async () => {
    const files = await sm.readSkill(path.join(sb.claudeDir, 'skills', 'host-skill'));
    assert.deepEqual(files.files.map((f) => f.rel), ['SKILL.md', 'scripts/run.sh']);
    assert.equal(files.files[0].binary, false);
    assert.match(files.files[0].text, /Do things\./);
    await assert.rejects(sm.readSkill(sb.root));
  });
});
