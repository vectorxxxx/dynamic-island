param(
    [Parameter(Mandatory)][string]$WorkflowId,
    [string]$BaseUrl = 'http://127.0.0.1:8787',
    [ValidateSet('launch','event')][string]$State = 'launch',
    [string]$Title,
    [string]$Detail,
    [ValidateSet('queued','running','need_confirm','done','error')][string]$EventState = 'running',
    [string]$RunId,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$registryPath = $env:DYNAMIC_ISLAND_WORKFLOWS
if (!$registryPath) {
    $root = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { Join-Path $HOME '.config' }
    $registryPath = Join-Path $root 'DynamicIsland/workflows.json'
}
if (!(Test-Path -LiteralPath $registryPath -PathType Leaf)) { throw '本机尚未配置工作流' }
$registry = Get-Content -LiteralPath $registryPath -Raw -Encoding UTF8 | ConvertFrom-Json
$matchesById = @($registry.workflows | Where-Object { $_.id -ceq $WorkflowId })
if ($matchesById.Count -gt 1) { throw '工作流 ID 重复' }
$item = $matchesById[0]
if (!$item -or $item.enabled -isnot [bool] -or !$item.enabled) { throw '未知或禁用的工作流' }
$body = [ordered]@{ workflowId = $WorkflowId; source = 'quicker' }
if ($State -eq 'launch') {
    if ($item.entryPoints -cnotcontains 'quicker') { throw '此工作流未开放 Quicker 入口' }
    $body.date = [DateTime]::UtcNow.AddHours(8).ToString('yyyy-MM-dd', [cultureinfo]::InvariantCulture)
    $body.dryRun = $true
} else {
    $body.state = $EventState.ToLowerInvariant()
    $body.title = if ([string]::IsNullOrWhiteSpace($Title)) { $item.title } else { $Title }
    if ($Detail) { $body.detail = $Detail }
    if ($RunId) { $body.runId = $RunId }
}
$json = ConvertTo-Json -InputObject $body -Compress
if ($DryRun) { return $json }
$uri = [uri]($BaseUrl.TrimEnd('/') + '/' + $State.ToLowerInvariant())
if ($uri.Host -ne '127.0.0.1' -or $uri.Scheme -ne 'http') { throw '仅支持本机 IPv4 回环服务' }
$headers = @{}
if ($env:DYNAMIC_ISLAND_TOKEN) { $headers.Authorization = 'Bearer ' + $env:DYNAMIC_ISLAND_TOKEN }
Invoke-RestMethod -Uri $uri -Method Post -Headers $headers -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($json)) -MaximumRedirection 0 -TimeoutSec 5
