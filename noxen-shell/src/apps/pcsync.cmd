<# :
@echo off
title NOXEN sync
set "NXFILE=%~f0"
powershell -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "iex ([IO.File]::ReadAllText($env:NXFILE, [Text.Encoding]::UTF8))"
pause
exit /b
#>
# NOXEN OS, GPLv3. Keeps the folder "NOXEN Tablet" of this computer the same as
# the folder "Computer" of your tablet, on the same Wi-Fi, while this window is
# open. It opens nothing else on either side. A file removed on one side goes to
# the bin of the other; one that changed on both is kept twice.
# This file holds the key of that folder: do not give it to anyone.
$ErrorActionPreference = 'Stop'
$ip = '@IP@'; $port = @PORT@; $key = '@KEY@'; $pin = '@PIN@'
$root = $env:NOXEN_SYNC_FOLDER; if (-not $root) { $root = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'NOXEN Tablet' }
$work = Join-Path $env:LOCALAPPDATA 'NOXEN sync'; if ($env:NOXEN_SYNC_WORK) { $work = $env:NOXEN_SYNC_WORK }
[void][IO.Directory]::CreateDirectory($root); [void][IO.Directory]::CreateDirectory($work)
$root = (Get-Item -LiteralPath $root).FullName.TrimEnd('\'); $known = Join-Path $work ($key.Substring(0, 8) + '.txt')
[Environment]::CurrentDirectory = $work; Set-Location -LiteralPath $work
$utf = New-Object Text.UTF8Encoding $false; $zero = New-Object DateTime 1970, 1, 1, 0, 0, 0, ([DateTimeKind]::Utc)
Add-Type -AssemblyName Microsoft.VisualBasic

function Say($t) { Write-Host ((Get-Date -Format 'HH:mm:ss') + '  ' + $t) }
# one request; the number the tablet answered with, 0 when it did not
function Ask($verb, $path, $q, $more) {
	$u = 'https://' + $script:ip + ':' + $port + $path; $s = '?'
	foreach ($k in $q.Keys) { $u += $s + $k + '=' + [Uri]::EscapeDataString([string]$q[$k]); $s = '&' }
	$a = @('-s', '-k', '--pinnedpubkey', $pin, '--connect-timeout', '4', '--speed-time', '30', '--speed-limit', '1', '-H', "X-Noxen-Key: $key", '-H', 'Expect:', '-X', $verb, '-w', '%{http_code}') + $more + @($u)
	$r = & curl.exe @a
	if ($LASTEXITCODE -ne 0) { return 0 }
	return [int]("$r".Trim())
}
# the tablet may have another address today: who on this network has the port open
function Find {
	$n = $script:ip.Substring(0, $script:ip.LastIndexOf('.') + 1)
	$c = 1..254 | ForEach-Object { $t = New-Object Net.Sockets.TcpClient; @{ a = $n + $_; t = $t; w = $t.ConnectAsync($n + $_, $port) } }
	Start-Sleep -Milliseconds 1500
	$open = $c | Where-Object { $_.w.Status -eq 'RanToCompletion' } | ForEach-Object { $_.a }
	$c | ForEach-Object { $_.t.Close() }
	$old = $script:ip
	foreach ($a in $open) { $script:ip = $a; if ((Ask 'GET' '/list' @{} @('-o', 'l.txt')) -eq 200) { return $true } }
	$script:ip = $old; return $false
}
function Full($rel) { Join-Path $root $rel.Replace('/', '\') }
function Secs($f) { [long][Math]::Floor(($f.LastWriteTimeUtc - $zero).TotalSeconds) }
function Here {
	$h = @{}
	Get-ChildItem -LiteralPath $root -Recurse -File -Force | ForEach-Object {
		$rel = $_.FullName.Substring($root.Length + 1).Replace('\', '/')
		if ($rel -notmatch '(^|/)[.~]' -and $rel -notmatch '(^|/)(desktop\.ini|Thumbs\.db)$') { $h[$rel] = "$($_.Length) $(Secs $_)" }
	}
	return $h
}
function Take($rel, $as, $is) {
	if ((Ask 'GET' '/get' @{ p = $rel } @('-o', 'd.part')) -ne 200) { return $false }
	$size, $when = $is.Split(' ')
	if ((Get-Item -LiteralPath 'd.part').Length -ne [long]$size) { return $false }
	$to = Full $as; [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
	[IO.File]::SetLastWriteTimeUtc((Join-Path $work 'd.part'), $zero.AddSeconds([long]$when))
	# the version it had here goes to the bin
	if (Test-Path -LiteralPath $to) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($to, 'OnlyErrorDialogs', 'SendToRecycleBin') }
	Move-Item -LiteralPath 'd.part' -Destination $to
	Say "from the tablet:  $as"; return $true
}
function Give($rel, $is, $was) {
	Copy-Item -LiteralPath (Full $rel) -Destination 'u.part' -Force
	$t = $is.Split(' ')[1]; $w = 0; if ($was) { $w = $was.Split(' ')[1] }
	$n = Ask 'POST' '/put' @{ p = $rel; t = $t; was = $w } @('-T', 'u.part', '-o', 'NUL')
	Remove-Item -LiteralPath 'u.part'
	if ($n -eq 507) { Say 'The tablet is full' }
	if ($n -ne 200) { return $false }
	Say "to the tablet:    $rel"; return $true
}
function Round {
	$n = Ask 'GET' '/list' @{} @('-o', 'l.txt')
	if ($n -ne 200) { return $n }
	$there = @{}
	foreach ($l in [IO.File]::ReadAllText((Join-Path $work 'l.txt'), $utf).Split("`n")) { $f = $l.Split("`t"); if ($f.Length -eq 3) { $there[$f[2]] = $f[0] + ' ' + $f[1] } }
	$here = Here
	$last = @{}; if (Test-Path -LiteralPath $known) { foreach ($l in [IO.File]::ReadAllLines($known, $utf)) { $f = $l.Split("`t"); if ($f.Length -eq 2) { $last[$f[1]] = $f[0] } } }
	# one side all empty at once is a drive that is not there, not a wish
	if ($last.Count -gt 3 -and ($here.Count -eq 0 -or $there.Count -eq 0)) { $last = @{} }
	$now = @{}
	foreach ($rel in (@($here.Keys) + @($there.Keys) | Sort-Object -Unique -CaseSensitive)) {
		$h = $here[$rel]; $t = $there[$rel]; $l = $last[$rel]
		# Windows has no name with these: such a file stays on the tablet
		if (-not $h -and $rel -match '[<>:"|?*]|[. ](/|$)') { continue }
		try {
			if ($h -eq $t) { $now[$rel] = $h }
			elseif ($h -and $t) {
				if ($h -eq $l) { if (Take $rel $rel $t) { $now[$rel] = $t } else { $now[$rel] = $l } }
				elseif ($t -eq $l) { if (Give $rel $h $t) { $now[$rel] = $h } else { $now[$rel] = $l } }
				else {
					$x = [IO.Path]::GetExtension($rel); $as = $rel.Substring(0, $rel.Length - $x.Length) + ' (tablet)' + $x
					if ((Take $rel $as $t) -and (Give $rel $h $t)) { $now[$rel] = $h } elseif ($l) { $now[$rel] = $l }
				}
			}
			elseif ($h) {
				if ($l -eq $h) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile((Full $rel), 'OnlyErrorDialogs', 'SendToRecycleBin'); Say "to the bin here:  $rel" }
				elseif (Give $rel $h $null) { $now[$rel] = $h }
			}
			elseif ($l -eq $t) {
				if ((Ask 'POST' '/bin' @{ p = $rel; was = $t.Split(' ')[1] } @('-o', 'NUL')) -eq 200) { Say "to the bin there: $rel" } else { $now[$rel] = $l }
			}
			elseif (Take $rel $rel $t) { $now[$rel] = $t }
		} catch { Say "$rel : $($_.Exception.Message)"; if ($l) { $now[$rel] = $l } }
	}
	$text = ($now.Keys | ForEach-Object { $now[$_] + "`t" + $_ }) -join "`r`n"
	[IO.File]::WriteAllText("$known.new", $text, $utf); Move-Item -LiteralPath "$known.new" -Destination $known -Force
	return 200
}

Write-Host "NOXEN sync`n`n  $root`n  is the folder Computer on the tablet. Leave this window open.`n"
$was = ''; $turns = [int]$env:NOXEN_SYNC_TURNS
for ($i = 1; ; $i++) {
	$n = 0; try { $n = Round } catch { Say $_.Exception.Message }
	if ($n -eq 0 -and $ip -ne '127.0.0.1' -and (Find)) { $n = Round }
	$is = 'Waiting for the tablet: is it on, on this Wi-Fi?'
	if ($n -eq 200) { $is = 'Connected' } elseif ($n -eq 403) { $is = 'The tablet does not know this file any more: get it again from its page' }
	if ($is -ne $was) { Say $is; $was = $is }
	if ($turns -and $i -ge $turns) { break }
	Start-Sleep -Seconds $(if ($turns) { 1 } elseif ($n -eq 200) { 15 } else { 40 })
}
