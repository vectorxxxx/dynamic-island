import { createServer } from 'node:http'
import { randomUUID } from 'node:crypto'
import { pathToFileURL } from 'node:url'
import { loadRegistry, validateRegistry } from '../scripts/validate-workflows.mjs'

const limit = 512 * 1024
const object = v => v !== null && typeof v === 'object' && !Array.isArray(v)
const valid = v => typeof v === 'string' && /\S/.test(v) && !v.includes('\0')
const guid = '[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}'
const demandQuery = new RegExp('^RowGuid=' + guid +
  '(?:&ProcessVersionInstanceGuid=' + guid + ')?(?:&WorkItemGuid=' + guid + ')?$', 'i')

function validDemandUrl(url, allowed) {
  if (!valid(url)) return false
  const [prefix, query, ...extra] = url.split('?')
  return !extra.length && allowed.has(prefix.toLowerCase()) && demandQuery.test(query ?? '')
}

function requireValue(ok, message = '参数无效', status = 400) {
  if (!ok) throw Object.assign(new Error(message), { status })
}

async function readBody(req) {
  const chunks = []
  let size = 0
  for await (const chunk of req.iterator({ destroyOnReturn: false })) {
    size += chunk.length
    requireValue(size <= limit, '请求体过大', 413)
    chunks.push(chunk)
  }
  const body = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks)))
  requireValue(object(body))
  return body
}

export function createHubServer({ token = process.env.DYNAMIC_ISLAND_TOKEN, registry = loadRegistry() } = {}) {
  validateRegistry(registry)
  const allowed = new Set((registry.demandUrlPrefixes ?? []).map(prefix => prefix.toLowerCase()))
  const workflows = registry.workflows.filter(w => w.enabled)
  const tasks = new Map()
  let badges = {}
  return createServer(async (req, res) => {
    const reply = (data, status = 200) => {
      res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Cache-Control': 'no-store' })
      res.end(JSON.stringify(data))
    }
    try {
      const { pathname, searchParams } = new URL(req.url, registry.hub)
      if (req.method === 'GET') {
        if (pathname === '/health') return reply({ ok: true })
        if (pathname === '/workflows') {
          const q = (searchParams.get('q') || '').trim().toLowerCase()
          return reply({ workflows: workflows.filter(w =>
            [w.id, w.title, w.skill, w.group, ...w.aliases].some(s => s.toLowerCase().includes(q))) })
        }
        if (pathname === '/status') {
          const active = [...tasks.values()]
          return reply({ tasks: active, pending: active.filter(t => t.state === 'need_confirm'), badges })
        }
      }
      requireValue(req.method === 'POST', '接口不存在', 404)
      requireValue(!token || req.headers.authorization === 'Bearer ' + token, '未授权', 401)
      const b = await readBody(req)
      if (['/hook/claude', '/hook/codex', '/hook/antigravity'].includes(pathname)) return reply({ ok: true, simulated: true })
      const { workflowId, source, runId, state, title, detail, payload, timestamp } = b
      const flow = workflows.find(w => w.id === workflowId)
      if (workflowId !== undefined || pathname === '/launch') {
        requireValue(valid(workflowId))
        const unreadEvent = pathname === '/event' && source === 'oa-ext' && workflowId === 'oa-unread-today'
        requireValue(flow || unreadEvent, '未知工作流', 404)
      }
      const now = new Date().toISOString()
      function save(task) {
        if (['done', 'error'].includes(task.state)) tasks.delete(task.runId)
        else {
          requireValue(tasks.has(task.runId) || tasks.size < 128, '任务队列已满', 429)
          tasks.set(task.runId, task)
        }
        reply(task)
      }
      if (pathname === '/launch') {
        requireValue(flow.entryPoints.includes(source), '入口无效')
        if ('date' in b) requireValue(valid(b.date) && /^\d{4}-\d\d-\d\d$/.test(b.date) &&
          Number.isFinite(Date.parse(b.date)) && new Date(b.date).toISOString().startsWith(b.date))
        if ('prompt' in b) requireValue(valid(b.prompt) && [...b.prompt].length <= 4000)
        if ('dryRun' in b) requireValue(typeof b.dryRun === 'boolean')
        const c = b.context
        if (c != null) requireValue(object(c))
        if (flow.contextMode === 'demand') requireValue(c?.workflow === workflowId &&
          ['create', 'feedback'].includes(c.mode) && validDemandUrl(c.demand?.url, allowed), '缺少有效的 OA 需求上下文')
        return save({ runId: randomUUID(), workflowId, source, title: flow.title, state: 'queued', dryRun: true, timestamp: now })
      }
      if (pathname === '/event') {
        requireValue(valid(source) && valid(title) && ['queued','running','need_confirm','done','error','badge'].includes(state))
        if ('runId' in b) requireValue(valid(runId))
        if ('timestamp' in b) requireValue(valid(timestamp) && Number.isFinite(Date.parse(timestamp)))
        if ('detail' in b) requireValue(typeof detail === 'string')
        if ('payload' in b) requireValue(object(payload))
        if (state === 'badge') {
          requireValue(object(payload))
          badges = payload
          return reply({ ok: true })
        }
        const prev = tasks.get(runId)
        if (workflowId === undefined && prev?.workflowId === 'oa-unread-today') {
          requireValue(source === 'oa-ext', '未知工作流', 404)
        }
        requireValue(!prev?.workflowId || !workflowId || prev.workflowId === workflowId, '工作流冲突', 409)
        return save({ ...prev, runId: runId ?? randomUUID(), workflowId: workflowId ?? prev?.workflowId,
          source, state, title, detail, payload, timestamp: timestamp ?? now })
      }
      if (pathname === '/confirm') {
        requireValue(valid(runId) && ['approve','reject'].includes(b.decision) && (!('note' in b) || typeof b.note === 'string'))
        const task = tasks.get(runId)
        requireValue(task, '未知任务', 404)
        requireValue(task.state === 'need_confirm', '任务未等待确认', 409)
        return save({ ...task, decision: b.decision, note: b.note, timestamp: now,
          state: b.decision === 'approve' ? 'running' : 'error' })
      }
      reply({ error: '接口不存在' }, 404)
    } catch (err) {
      req.resume()
      reply({ error: err.status ? err.message : '无效的 JSON 请求' }, err.status || 400)
    }
  })
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const server = createHubServer()
  server.listen(Number(process.env.PORT || 8787), '127.0.0.1', () =>
    console.log('模拟总线已启动 http://127.0.0.1:' + server.address().port))
  for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, () => server.close())
}
