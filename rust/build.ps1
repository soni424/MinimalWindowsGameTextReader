# Tests, builds and packs Game Text Reader. The result is a folder and a ZIP under dist\.
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Install Rust from https://rustup.rs first (the MSVC version, with the Visual Studio build tools).' }
function Invoke-Step([string]$What, [scriptblock]$Step) {
    Write-Output "== $What"
    & $Step
    if ($LASTEXITCODE -ne 0) { throw "$What failed; nothing was packed." }
}
Push-Location $PSScriptRoot
try {
    if (!$SkipTests) {
        Invoke-Step 'Tests' { cargo test --workspace --locked --quiet }
        Invoke-Step 'Code check' { cargo clippy --workspace --all-targets --locked --quiet -- -D warnings }
    }
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $revision = (git rev-parse --short HEAD).Trim()
    if (git status --porcelain -- .) { $revision += '-dirty' }
    $stamp = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssZ')
    $env:GTR_BUILD = "build $stamp-$revision"
    # The compiler writes the folders of its sources into the program, and with them the name of whoever builds it.
    $home_folder = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $neutral = "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$home_folder=cargo', '--remap-path-prefix=$PSScriptRoot=source']"
    Invoke-Step 'Release build' { cargo build --release --locked --bin GameTextReader --config $neutral }
    $content = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes("$PSScriptRoot\target\release\GameTextReader.exe"))
    if ($content.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'The program contains the path of your user folder; nothing was packed.' }

    $folder = Join-Path $PSScriptRoot "dist\$stamp\GameTextReader"
    New-Item -ItemType Directory -Force $folder | Out-Null
    Copy-Item target\release\GameTextReader.exe, RELEASE_NOTES.md $folder
    Copy-Item README.md (Join-Path $folder 'README.md')

    # The licences of every library inside the program.
    $notices = [System.Collections.Generic.List[string]]::new()
    $notices.Add("Game Text Reader contains these libraries.`r`n")
    $packages = @{}
    $apache = $null
    (cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json).packages | ForEach-Object { $packages["$($_.name) v$($_.version)"] = $_ }
    $used = cargo tree -p game-text-reader --edges normal --prefix none --target x86_64-pc-windows-msvc | ForEach-Object { ($_ -replace ' \(.*$', '').Trim() } | Sort-Object -Unique
    foreach ($name in $used) {
        $p = $packages[$name]
        if (!$p -or !$p.source) { continue }
        $notices.Add("`r`n$('=' * 78)`r`n$name  -  $($p.license)`r`n$($p.repository)`r`n")
        $texts = Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|UNLICENSE)' }
        if (!$apache) { $apache = $texts | Where-Object { $_.Name -match 'APACHE' } | Select-Object -First 1 }
        if ($texts) { $texts | ForEach-Object { $notices.Add("`r`n" + (Get-Content $_.FullName -Raw)) } }
        elseif ($p.license -match 'Apache-2.0') { $notices.Add("`r`nUsed under the Apache License 2.0, which is printed at the end of this file.`r`n") }
        else { throw "$name comes without the text of its licence ($($p.license))." }
    }
    $notices.Add("`r`n$('=' * 78)`r`nEnglish word lists from SymSpell  -  MIT`r`nhttps://github.com/wolfgarbe/SymSpell`r`n")
    $notices.Add("`r`n" + (Get-Content core\data\SYMSPELL-LICENSE.txt -Raw))
    $notices.Add("`r`n$('=' * 78)`r`nApache License 2.0`r`n`r`n" + (Get-Content $apache.FullName -Raw))
    [IO.File]::WriteAllText((Join-Path $folder 'THIRD-PARTY-NOTICES.txt'), ($notices -join ''))

    if (!$SkipTests) { Invoke-Step 'A walk through the packed program' { & "$PSScriptRoot\bench\ui-smoke.ps1" -Exe (Join-Path $folder 'GameTextReader.exe') } }
    # A virus scanner may hold the program for a moment after it ran.
    for ($i = 0; $i -lt 40; $i++) {
        try { [IO.File]::Open((Join-Path $folder 'GameTextReader.exe'), 'Open', 'Read', 'None').Close(); break } catch { Start-Sleep -Milliseconds 500 }
    }
    $zip = Join-Path $PSScriptRoot "dist\GameTextReader-$version-$stamp-$revision-win-x64.zip"
    Compress-Archive -LiteralPath $folder -DestinationPath $zip -CompressionLevel Optimal
    Write-Output "Version: $version ($env:GTR_BUILD)"
    Write-Output "Program: $folder\GameTextReader.exe"
    Write-Output "ZIP:     $zip"
    Write-Output "SHA-256: $((Get-FileHash -LiteralPath $zip).Hash)"
} finally {
    Remove-Item Env:GTR_BUILD -ErrorAction SilentlyContinue
    Pop-Location
}
