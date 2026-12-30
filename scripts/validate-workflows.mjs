import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import Ajv2020 from 'ajv/dist/2020.js'
import addFormats from 'ajv-formats'
import schema from '../config/workflows.schema.json' with { type: 'json' }

const ajv = new Ajv2020({ strict: true, allErrors: true })
addFormats(ajv)
const check = ajv.compile(schema)

export function validateRegistry(input) {
  if (!check(input)) throw new Error(ajv.errorsText(check.errors, { separator: '\n' }))
  const ids = new Set()
  const native = new Set()
  const clipboard = new Set()
  for (const workflow of input.workflows) {
    assert(!ids.has(workflow.id), '工作流 ID 重复')
    ids.add(workflow.id)
    if (workflow.nativeAction) {
      assert(!native.has(workflow.nativeAction), '原生功能绑定重复')
      native.add(workflow.nativeAction)
    }
    if (workflow.clipboardKeywords || workflow.contextMode === 'demand') {
      const action = workflow.clipboardAction ?? workflow.id
      assert(!clipboard.has(action), '剪贴板动作重复')
      clipboard.add(action)
    }
    for (const key of ['aliases', 'entryPoints', 'clipboardKeywords']) {
      const values = workflow[key] ?? []
      assert.equal(new Set(values.map(v => v.trim().toLowerCase())).size, values.length, key + ' 重复')
    }
  }
  for (const prefix of input.demandUrlPrefixes ?? []) {
    const url = new URL(prefix)
    assert(url.protocol === 'https:' && !url.username && !url.password && !url.search && !url.hash,
      '单据地址前缀必须是 HTTPS 页面地址')
  }
  return input
}

export function registryPath() {
  return process.env.DYNAMIC_ISLAND_WORKFLOWS || join(
    process.env.LOCALAPPDATA || join(homedir(), '.config'), 'DynamicIsland', 'workflows.json')
}

export function loadRegistry(path = registryPath()) {
  let contents
  try {
    contents = readFileSync(path, 'utf8')
  } catch (err) {
    if (err.code !== 'ENOENT') throw err
    return validateRegistry({ version: 1, updatedAt: new Date(0).toISOString(),
      hub: 'http://127.0.0.1:8787', workflows: [] })
  }
  return validateRegistry(JSON.parse(contents.replace(/^\uFEFF/, '')))
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const registry = loadRegistry(process.argv[2])
  console.log('注册表校验通过，共 ' + registry.workflows.length + ' 个工作流。')
}
