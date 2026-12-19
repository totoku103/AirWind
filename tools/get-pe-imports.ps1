param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
$peBytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Path).Path)
function U16([int]$At) { [BitConverter]::ToUInt16($peBytes, $At) }
function U32([int]$At) { [BitConverter]::ToUInt32($peBytes, $At) }
$peStart = U32 0x3c
if ((U32 $peStart) -ne 0x4550) { throw 'Invalid PE signature.' }
$optional = $peStart + 24
if ((U16 $optional) -ne 0x20b) { throw 'Expected a PE32+ image.' }
$sectionStart = $optional + (U16 ($peStart + 20))
$sectionCount = U16 ($peStart + 6)
function RvaOffset([uint32]$Rva) {
    for ($i = 0; $i -lt $sectionCount; $i++) {
        $at = $sectionStart + $i * 40
        $address = U32 ($at + 12)
        $length = [Math]::Max((U32 ($at + 8)), (U32 ($at + 16)))
        if ($Rva -ge $address -and $Rva -lt $address + $length) { return (U32 ($at + 20)) + $Rva - $address }
    }
    if ($Rva -lt (U32 ($optional + 60))) { return $Rva }
    throw 'PE RVA does not map to a section.'
}
function ImportName([uint32]$Rva) {
    $start = [int](RvaOffset $Rva)
    $end = [Array]::IndexOf($peBytes, [byte]0, $start)
    if ($end -lt $start) { throw 'Unterminated PE import name.' }
    [Text.Encoding]::ASCII.GetString($peBytes, $start, $end - $start)
}
$names = New-Object 'System.Collections.Generic.List[string]'
foreach ($table in @(@{index=1; size=20; nameOffset=12}, @{index=13; size=32; nameOffset=4})) {
    $rva = U32 ($optional + 112 + $table.index * 8)
    if (-not $rva) { continue }
    $at = RvaOffset $rva
    $terminated = $false
    for ($i = 0; $i -lt 4096; $i++) {
        $nameRva = U32 ($at + $table.nameOffset)
        if (-not $nameRva) { $terminated = $true; break }
        if ($table.index -eq 13 -and -not ((U32 $at) -band 1)) { throw 'Unsupported delay-import address format.' }
        $names.Add((ImportName $nameRva))
        $at += $table.size
    }
    if (-not $terminated) { throw 'PE import table exceeds its bound.' }
}
$names | Sort-Object -Unique
