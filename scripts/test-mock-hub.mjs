import assert from 'node:assert/strict'
import { createHubServer } from '../server/mock-hub.mjs'

const prefix = 'https://example.org/items/detail'
const base = {
  id: 'sample', title: '示例任务', skill: 'example-tool', group: '测试', aliases: ['sample-alias'],
  contextMode: 'none', enabled: true, entryPoints: ['utools'], requiresApproval: true, defaultPrompt: '预览'
}
const registry = {
  version: 1, hub: 'http://127.0.0.1:8787', updatedAt: new Date().toISOString(),
  demandUrlPrefixes: [prefix, 'https://example.org/items/splitdetail'],
  workflows: [base,
    { ...base, id: 'hidden', enabled: false },
    { ...base, id: 'form', skill: 'example-form', contextMode: 'demand', aliases: ['fill'], entryPoints: ['oa-ext'] }]
}

async function test(token, run, config = registry) {
  const server = createHubServer({ token, registry: config })
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
  try {
    await run(async (path, body, status = 200, auth = '') => {
      const response = await fetch('http://127.0.0.1:' + server.address().port + path, {
        method: body === undefined ? 'GET' : 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: auth },
        body: typeof body === 'string' ? body : JSON.stringify(body)
      })
      const data = await response.json()
      assert.equal(response.status, status, path + ' ' + JSON.stringify(data).slice(0, 150))
      return data
    })
  } finally {
    await new Promise(resolve => server.close(resolve))
  }
}

const launch = { workflowId: 'sample', source: 'utools', dryRun: false }
await test('', async request => {
  assert.equal((await request('/health')).ok, true)
  assert.equal((await request('/workflows')).workflows.length, 2)
  assert.equal((await request('/workflows?q=FiLL')).workflows[0].skill, 'example-form')
  assert.deepEqual((await request('/workflows?q=sample-alias')).workflows.map(w => w.id), ['sample'])
  await request('/launch', '{', 400)
  await request('/launch', { ...launch, workflowId: 'unknown' }, 404)
  await request('/launch', { ...launch, prompt: '中'.repeat(180000) }, 413)
  await request('/launch', { ...launch, workflowId: 'hidden' }, 404)
  const demand = { workflowId: 'form', source: 'oa-ext' }
  await request('/launch', demand, 400)
  await request('/launch', { ...demand, context: {} }, 400)
  const context = { workflow: demand.workflowId, mode: 'create', demand: {
    url: prefix + '?RowGuid=12345678-1234-1234-1234-123456789abc'
  } }
  for (const url of [
    context.demand.url.replace('https:', 'http:'),
    context.demand.url.replace('example.org', 'example.org.invalid'),
    context.demand.url.replace('/detail', '/other'),
    context.demand.url + '&extra=1',
    context.demand.url + '?extra',
    context.demand.url.slice(0, -1)
  ]) await request('/launch', { ...demand, context: { ...context, demand: { url } } }, 400)
  const config = await request('/launch', { ...demand, context })
  const event = { source: 'oa-ext', title: '测试任务' }
  await request('/event', { ...event, runId: config.runId, state: 'done' })
  const task = await request('/launch', launch)
  assert.equal(task.dryRun, true)
  assert.equal(task.state, 'queued')
  const { runId } = task
  assert.ok(runId)
  const payload = { unread: 3, pendingRead: 1, collector: 'online' }
  await request('/event', { ...event, state: 'badge', payload })
  await request('/event', { ...event, runId, state: 'need_confirm' })
  const status = await request('/status')
  assert.deepEqual(status.badges, payload)
  assert.equal(status.pending[0].runId, runId)
  assert.equal((await request('/confirm', { runId, decision: 'approve' })).state, 'running')
  assert.equal((await request('/status')).pending.length, 0)
  await request('/confirm', { runId, decision: 'approve' }, 409)
  await request('/event', { ...event, runId, state: 'need_confirm' })
  assert.equal((await request('/confirm', { runId, decision: 'reject' })).state, 'error')
  assert.deepEqual((await request('/status')).tasks, [])
  const unread = { source: 'oa-ext', workflowId: 'oa-unread-today', runId: 'unread-1', title: '今日未读', state: 'running' }
  assert.equal((await request('/event', { ...unread, state: 'queued' })).state, 'queued')
  const running = await request('/event', unread)
  assert.equal(running.state, 'running')
  assert.equal(running.workflowId, unread.workflowId)
  await request('/launch', unread, 404)
  await request('/event', { ...unread, workflowId: 'unknown' }, 404)
  await request('/event', { ...unread, source: 'island' }, 404)
  await request('/event', { ...unread, source: 'island', workflowId: undefined }, 404)
  assert.deepEqual((await request('/status')).tasks, [running])
  for (const hook of ['claude', 'codex', 'antigravity']) assert.equal((await request('/hook/' + hook, {})).simulated, true)
})
await test('test-token', async request => {
  await request('/health')
  for (const path of ['/launch','/event','/confirm','/hook/claude','/hook/codex','/hook/antigravity']) await request(path, {}, 401)
  await request('/hook/antigravity', {}, 401, 'Bearer wrong')
  await request('/hook/antigravity', '{', 400, 'Bearer test-token')
  await request('/hook/antigravity', { conversationId: 'a', hookEventName: 'Stop' }, 200, 'Bearer test-token')
  await request('/launch', launch, 401, 'Bearer wrong')
  await request('/launch', launch, 200, 'Bearer test-token')
})
await test('', async request => {
  await request('/launch', { workflowId: 'form', source: 'oa-ext', context: {
    workflow: 'form', mode: 'create', demand: { url: prefix + '?RowGuid=12345678-1234-1234-1234-123456789abc' }
  } }, 400)
}, { ...registry, demandUrlPrefixes: [] })
console.log('模拟总线测试通过，已关闭临时服务。')
