#requires -Version 7.0
 # Island adapter based on disk-cleanup/scripts/disk-clean.ps1. Keep root and deletion guards.
param($SourceScript,[string[]]$Ids,[switch]$Execute,[switch]$Permanent,[switch]$AllowRecent,$RecentHours,
    [string[]]$RecycleBinDrives,[switch]$ConfigureCleanmgr,$DataDir,$RulesPath="$([IO.Path]::GetDirectoryName($SourceScript))\..\references\rules.json")
$ErrorActionPreference='Stop'
. "$([IO.Path]::GetDirectoryName($SourceScript))\disk-common.ps1"
function Assert-Target($Path){
    if((Test-ProtectedPath $Path $config) -or (Test-ReparsePointChain $Path)){throw "受保护路径或联接 $Path"}
}
function Write-Record($Id,$Path,$Status,$Reason,$Size=$null){
    $line=@{bytes=$Size;utc=[datetime]::UtcNow;id=$Id;path=$Path;status=$Status;reason=$Reason;permanent=$Permanent.IsPresent;allowRecent=$AllowRecent.IsPresent;recentHours=$RecentHours}|ConvertTo-Json -Compress
    if($writer){$writer.WriteLine($line)}
    Write-Output $line
}
function Invoke-Manager($Argument){
    $process=Start-Process -FilePath $manager.path -ArgumentList $Argument -Wait -PassThru
    if($process.ExitCode -ne 0){throw "cleanmgr exit $($process.ExitCode)"}
}
$code=5
$writer=$null
try{
    if($Permanent){throw "脚本禁止永久删除"}
    $config=Get-DiskCleanupConfig $RulesPath
    $d=$config.defaults
    $RecentHours=[int]($RecentHours ?? $d.recentHours)
    if($RecentHours -lt 0 -or $RecentHours -gt 87600){throw 'RecentHours 无效'}
    $manager=Resolve-TrustedTool cleanmgr $d
    if($ConfigureCleanmgr){
        if($PSBoundParameters.ContainsKey('Ids') -or $Execute){throw 'ConfigureCleanmgr 与 Ids/Execute 互斥'}
        if(!$manager.path){exit 4}
        $code=1
        Invoke-Manager "/sageset:$($d.cleanmgrProfileId)"
        exit 0
    }
    if(!$Ids){throw '必须指定 Ids'}
    $lookup=@{}
    foreach($r in $config.rules){$lookup[$r.id]=$r}
    foreach($item in (ConvertFrom-Json -InputObject $env:ISLAND_SELECTED_ARTIFACTS)){
        if($item.id -notmatch '^artifact-[0-9]+$' -or $item.kind -ne 'artifact' -or $Permanent){throw '开发目录参数无效'}
        $lookup[$item.id]=$item
    }
    $batch=[ordered]@{}
    foreach($id in ($Ids -split ',')){
        $id=$id.Trim()
        if(!$lookup[$id]){throw "未知 ID $id"}
        $batch[$id]=$lookup[$id]
    }
    $code=2
    $plan=[Collections.Generic.List[object]]::new()
    foreach($r in $batch.Values){
        if($r.risk -eq 'high' -or $r.kind -in 'deny','report-only'){throw "禁止清理 $($r.id) $($r.kind)"}
        if($r.kind -eq 'recycle-bin'){
            Write-Output '清空回收站不受 RecentHours 保护'
            if($batch.Count -ne 1 -or !$RecycleBinDrives -or ($RecycleBinDrives -notmatch '^[a-z]$')){throw '须单独指定回收站和有效 RecycleBinDrives'}
            foreach($drive in $RecycleBinDrives|Sort-Object -Unique){$plan.Add(@{rule=$r;path=$drive})}
        }elseif($r.kind -eq 'artifact'){
            $path=$r.path
            Assert-Target $path
            if(!(Test-Path -LiteralPath $path -PathType Container)){throw "目录已变，请重新扫描 $path"}
            $plan.Add(@{rule=$r;path=$path;directory=$true})
        }elseif($r.kind -eq 'directory-contents'){
            $path=Expand-RulePath $r.path
            Assert-Target $path
            if(!(Test-Path -LiteralPath $path)){Write-Output "$path missing";continue}
            if(!(Test-Path -LiteralPath $path -PathType Container)){throw '目标不是目录'}
            foreach($child in Get-ChildItem -LiteralPath $path -Force){
                if($child.Attributes -band [IO.FileAttributes]::ReparsePoint){
                    $plan.Add(@{rule=$r;path=$child.FullName;state='reparse'})
                    continue
                }
                Assert-Target $child.FullName
                $plan.Add(@{rule=$r;path=$child.FullName;directory=$child.PSIsContainer})
            }
        }
    }
    foreach($r in $batch.Values){
        if($r.kind -ne 'native-command'){continue}
        $code=4
        $path=$null
        if($r.handler -eq 'cleanmgr'){
            $status=Get-CleanmgrProfileStatus $d.cleanmgrProfileId
            if($status.status -ne 'configured'){
                Write-Output "$($status.status) $($r.setupHint)"
            }
            if($status.hasSensitiveItems){Write-Output "警告：敏感项 $($status.sensitiveItems)"}
            if($status.status -ne 'configured'){throw $r.setupHint}
            if(!$manager.path){throw '未找到 cleanmgr.exe'}
        }else{
            $path=Get-RuleLocation $r $d
            $code=2
            Assert-Target $path
        }
        $plan.Add(@{rule=$r;path=$path})
    }
    $code=2
    $auditRoot=Get-DiskCleanupDataDir $DataDir
    foreach($entry in $plan){
        if($entry.path -and $entry.rule.kind -ne 'recycle-bin'){
            if(Test-InTree "$auditRoot\logs\cleanup-audit.jsonl" $entry.path){throw '候选包含审计日志'}
            if($entry.state -eq 'reparse'){continue}
            $info=Get-SafeDirectoryInventory $entry.path $RecentHours
            if($info.rootIsReparse -or $info.containsReparse){
                if($entry.rule.kind -ne 'directory-contents'){throw "联接 $($entry.path)"}
                Assert-Target (Expand-RulePath $entry.rule.path)
                $entry.state='reparse'
                continue
            }
            $entry.bytes=$info.logicalBytes
            $entry.state=$info.recentStatus
            if($entry.rule.kind -eq 'artifact'){
                if($info.logicalBytes -ne $entry.rule.bytes){$entry.state="changed"}
            }
        }
    }
    $code=1
    if($Execute){
        $writer=Open-AuditLog $DataDir
        Write-Record ($batch.Keys -join ',') $null start '预检完成'
    }
    $done=$failed=$skipped=0
    foreach($entry in $plan){
        $r=$entry.rule
        $path=$entry.path
        try{
            $state=$entry.state
            if($Execute -and $r.kind -eq 'native-command' -and $state -and $state -notin 'reparse','changed'){
                Assert-Target $path
                $check=Get-SafeDirectoryInventory $path $RecentHours
                if($check.rootIsReparse -or $check.containsReparse){$state='reparse'}
                elseif($check.recentStatus -eq 'unknown' -or $state -eq 'unknown'){$state='unknown'}
                elseif($check.recentStatus -eq 'recent'){$state='recent'}
            }
            if($state -in 'reparse','unknown','changed' -or ($state -eq 'recent' -and !$AllowRecent)){
                Write-Record $r.id $path skipped $state
                $skipped++
                continue
            }
            if($r.kind -in 'artifact','directory-contents'){
                Assert-Target $path
                $recordType=if($Execute){'candidate'}else{'preview'}
                Write-Record $r.id $path $recordType $null $entry.bytes
                continue
            }
            $message=$null
            if($r.kind -eq 'native-command'){
                $message=if($r.handler -eq 'cleanmgr'){
                    "cleanmgr.exe /sagerun:$($d.cleanmgrProfileId)（系统清理配置已就绪）"
                }else{$r.command}
            }
            if(!$Execute){
                if($message){Write-Output $message}
                Write-Record $r.id $path preview $r.command
                continue
            }
            Write-Record $r.id $path pending $r.command
            switch($r.kind){
                recycle-bin {Clear-RecycleBin -DriveLetter $path -Force -ErrorAction Stop}
                native-command {
                    if($r.handler -eq 'cleanmgr'){
                        $now=Get-CleanmgrProfileStatus $d.cleanmgrProfileId
                        if($now.status -ne 'configured' -or (Compare-Object $status.selectedItems $now.selectedItems)){throw 'cleanmgr 配置已变'}
                        Invoke-Manager "/sagerun:$($d.cleanmgrProfileId)"
                    }else{
                        if((Get-RuleLocation $r $d) -ne $path){throw '缓存路径已变'}
                        $name,$arguments=if($r.handler -eq 'uv-cache-clean'){'uv',@('cache','clean')}else{'pnpm',@('store','prune')}
                        $exe=(Resolve-TrustedTool $name $d).path
                        $null=Invoke-DiskProcess $exe $arguments 600
                    }
                }
            }
            Write-Record $r.id $path done $r.command
            if($message){Write-Output $message}
            $done++
        }catch{Write-Record $r.id $path failed $_.Exception.Message;$failed++}
    }
    if($Execute -and ($failed -or $skipped)){
        if($done){exit 3}
        if($failed){exit 1}
        exit 2
    }
    if(!$plan.Count){Write-Output '无候选内容'}
    exit 0
}catch{[Console]::Error.WriteLine($_.Exception.Message);exit $code}
finally{if($writer){$writer.Dispose()}}
