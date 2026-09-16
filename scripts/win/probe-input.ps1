# Input probe for the interactive session. ASCII only: pwsh reads stdin scripts as GBK.
# Injects cursor moves and a left-button drag so the instance's behaviour can be checked from SSH.
param(
  [string]$Mode = 'move',
  [int]$X = 0,
  [int]$Y = 0,
  [int]$Dx = 0,
  [int]$Dy = 0
)
Add-Type -Namespace Native -Name Input -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
'@
$LEFTDOWN = 0x0002
$LEFTUP = 0x0004
switch ($Mode) {
  'move' {
    [Native.Input]::SetCursorPos($X, $Y) | Out-Null
  }
  'drag' {
    [Native.Input]::SetCursorPos($X, $Y) | Out-Null
    Start-Sleep -Milliseconds 400
    # Release the button even if a step throws, or the system is left thinking it is held down.
    try {
      [Native.Input]::mouse_event($LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
      Start-Sleep -Milliseconds 250
      $steps = 20
      for ($i = 1; $i -le $steps; $i++) {
        $nx = $X + [int]($Dx * $i / $steps)
        $ny = $Y + [int]($Dy * $i / $steps)
        [Native.Input]::SetCursorPos($nx, $ny) | Out-Null
        Start-Sleep -Milliseconds 30
      }
      Start-Sleep -Milliseconds 250
    } finally {
      [Native.Input]::mouse_event($LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
    }
  }
  default { throw "unknown mode $Mode" }
}
