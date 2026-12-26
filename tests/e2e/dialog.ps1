# Preenche a janela "abrir/salvar" que o SavesGG do teste abriu (e so a dele).
param([int]$AppPid, [string]$Path)
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class W {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr h, P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, string l);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, int m, IntPtr w, IntPtr l);
  public static string Cls(IntPtr h){ var s=new StringBuilder(128); GetClassName(h,s,128); return s.ToString(); }
  public static List<IntPtr> Top(uint pid){ var r=new List<IntPtr>(); EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); if(p==pid&&IsWindowVisible(h)&&Cls(h)=="#32770") r.Add(h); return true; },IntPtr.Zero); return r; }
  public static List<IntPtr> Kids(IntPtr w){ var r=new List<IntPtr>(); EnumChildWindows(w,(h,l)=>{ r.Add(h); return true; },IntPtr.Zero); return r; }
}
'@
$end = (Get-Date).AddSeconds(15); $dlg = [IntPtr]::Zero
while ($dlg -eq [IntPtr]::Zero -and (Get-Date) -lt $end) { $t = [W]::Top($AppPid); if ($t.Count) { $dlg = $t[0] } else { Start-Sleep -Milliseconds 200 } }
if ($dlg -eq [IntPtr]::Zero) { Write-Output 'janela nao apareceu'; exit 1 }
Start-Sleep -Milliseconds 800
$edit = $null
foreach ($id in 1148, 1152, 1001) { $edit = [W]::Kids($dlg) | Where-Object { [W]::Cls($_) -eq 'Edit' -and [W]::GetDlgCtrlID($_) -eq $id } | Select-Object -First 1; if ($edit) { break } }
$ok = [W]::Kids($dlg) | Where-Object { [W]::Cls($_) -eq 'Button' -and [W]::GetDlgCtrlID($_) -eq 1 } | Select-Object -First 1
if (-not $edit -or -not $ok) { Write-Output "campo ou botao nao achado: $edit / $ok"; exit 2 }
[void][W]::SendMessage($edit, 0x000C, [IntPtr]::Zero, $Path)
Start-Sleep -Milliseconds 400
[void][W]::PostMessage($ok, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)
for ($i = 0; $i -lt 40 -and [W]::IsWindow($dlg); $i++) { Start-Sleep -Milliseconds 150 }
if ([W]::IsWindow($dlg)) { Write-Output 'a janela nao fechou'; exit 3 }
Write-Output 'ok'
