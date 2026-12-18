# Drives the two things a page script cannot: a real drag of a file from a window of its own onto the app (the same
# OLE drag Explorer starts), and the native file picker. It only ever touches the window of the given process:
# a drop happens only when the window under the pointer belongs to that process, otherwise the drag is cancelled.
#   -Mode drop : -Path <file> -X <client x> -Y <client y>   (client coordinates of the app's web view)
#   -Mode pick : -Path <file>                                (a file dialog of the process must be open)
# Exit code 0 done; 2 no window / no dialog; 4 the pointer was not over the app (nothing dropped).
param(
  [Parameter(Mandatory = $true)][int]$ProcessId,
  [Parameter(Mandatory = $true)][ValidateSet('drop', 'pick')][string]$Mode,
  [Parameter(Mandatory = $true)][string]$Path,
  [int]$X = 0,
  [int]$Y = 0
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Nat {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr e);
  public static IntPtr FindMain(uint pid) {
    IntPtr best = IntPtr.Zero; long area = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid || !IsWindowVisible(h) || GetWindow(h, 4) != IntPtr.Zero) return true;
      RECT r; GetWindowRect(h, out r);
      long a = (long)(r.R - r.L) * (r.B - r.T);
      if (a > area) { area = a; best = h; }
      return true;
    }, IntPtr.Zero);
    return best;
  }
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder sb, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, string text);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  // Types the path into the dialog's file name box (WM_SETTEXT) and presses Open (BM_CLICK). False when a control is missing.
  public static bool Answer(IntPtr dlg, string path) {
    IntPtr ex = FindWindowEx(dlg, IntPtr.Zero, "ComboBoxEx32", null);
    IntPtr cb = ex == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(ex, IntPtr.Zero, "ComboBox", null);
    IntPtr ed = cb == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(cb, IntPtr.Zero, "Edit", null);
    IntPtr ok = GetDlgItem(dlg, 1);
    if (ed == IntPtr.Zero || ok == IntPtr.Zero) return false;
    SendMessage(ed, 0x000C, IntPtr.Zero, path);
    SendMessage(ok, 0x00F5, IntPtr.Zero, IntPtr.Zero);
    return true;
  }
  // A visible window of the process (owned windows included) whose class is #32770: the system file dialog.
  public static IntPtr FindDialog(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid || !IsWindowVisible(h)) return true;
      var sb = new System.Text.StringBuilder(64); GetClassName(h, sb, 64);
      if (sb.ToString() == "#32770") { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  // Moves the pointer to (tx, ty) in small steps on its own thread, then releases the left button over the app
  // (or cancels the drag with Escape when the window under the pointer is not the app's).
  public static string Log = "";
  public static void Drive(int tx, int ty, IntPtr app) {
    var t = new System.Threading.Thread(() => {
      System.Threading.Thread.Sleep(400);
      POINT s; GetCursorPos(out s);
      for (int i = 1; i <= 30; i++) {
        SetCursorPos(s.X + (tx - s.X) * i / 30, s.Y + (ty - s.Y) * i / 30);
        System.Threading.Thread.Sleep(25);
      }
      System.Threading.Thread.Sleep(500);
      POINT q; q.X = tx; q.Y = ty; POINT cur; GetCursorPos(out cur);
      Log = "cursor " + cur.X + "," + cur.Y + " target " + tx + "," + ty + " under " + GetAncestor(WindowFromPoint(q), 2) + " app " + app;
      if (GetAncestor(WindowFromPoint(q), 2) == app) mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
      else { keybd_event(0x1B, 0, 0, UIntPtr.Zero); keybd_event(0x1B, 0, 2, UIntPtr.Zero); mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero); }
    });
    t.IsBackground = true;
    t.Start();
  }
}
'@
[void][Nat]::SetProcessDPIAware()

if ($Mode -eq 'pick') {
  $h = [IntPtr]::Zero
  for ($i = 0; $i -lt 40 -and $h -eq [IntPtr]::Zero; $i++) {
    $h = [Nat]::FindDialog([uint32]$ProcessId)
    if ($h -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 250 }
  }
  if ($h -eq [IntPtr]::Zero) { Write-Error 'no file dialog of the process'; exit 2 }
  Write-Output 'dialog found'
  if (-not [Nat]::Answer($h, $Path)) { Write-Error 'the dialog has no file name box or Open button'; exit 2 }
  Write-Output 'picked'
  exit 0
}

# drop
$hwnd = [Nat]::FindMain([uint32]$ProcessId)
if ($hwnd -eq [IntPtr]::Zero) { Write-Error 'no window for the process'; exit 2 }
[void][Nat]::ShowWindow($hwnd, 9)
# A synthetic Alt key press: Windows then lets this script bring the app window to the foreground.
[Nat]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Nat]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
[void][Nat]::SetForegroundWindow($hwnd)
Start-Sleep -Milliseconds 400
$pt = New-Object Nat+POINT; $pt.X = $X; $pt.Y = $Y
[void][Nat]::ClientToScreen($hwnd, [ref]$pt)
$root = [Nat]::GetAncestor([Nat]::WindowFromPoint($pt), 2)
if ($root -ne $hwnd) { Write-Error "the pointer target ($($pt.X),$($pt.Y)) is not over the app window; nothing dropped"; exit 4 }

$r = New-Object Nat+RECT; [void][Nat]::GetWindowRect($hwnd, [ref]$r)
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
# a small source window of our own, away from the app (right of it when there is room, else bottom right)
$fx = if ($r.R + 260 -lt $screen.Right) { $r.R + 30 } else { $screen.Right - 240 }
$fy = [Math]::Max(40, $screen.Bottom - 200)
$form = New-Object System.Windows.Forms.Form
$form.FormBorderStyle = 'FixedToolWindow'; $form.StartPosition = 'Manual'; $form.TopMost = $true
$form.Text = 'drag source'; $form.Size = New-Object System.Drawing.Size(220, 90); $form.Location = New-Object System.Drawing.Point($fx, $fy)
$label = New-Object System.Windows.Forms.Label
$label.Text = 'drag'; $label.Dock = 'Fill'; $label.TextAlign = 'MiddleCenter'
$form.Controls.Add($label)
$script:result = 'not started'
$label.Add_MouseDown({
  $script:result = 'dragging'
  [Nat]::Drive($pt.X, $pt.Y, $hwnd)
  $data = New-Object System.Windows.Forms.DataObject
  $files = New-Object System.Collections.Specialized.StringCollection
  [void]$files.Add($Path)
  $data.SetFileDropList($files)
  $effect = $label.DoDragDrop($data, [System.Windows.Forms.DragDropEffects]::Copy -bor [System.Windows.Forms.DragDropEffects]::Move)
  $script:result = "effect $effect"
  $form.Close()
})
$form.Add_Shown({
  $form.Activate()
  $c = $label.PointToScreen((New-Object System.Drawing.Point(40, 30)))
  [void][Nat]::SetCursorPos($c.X, $c.Y)
  Start-Sleep -Milliseconds 300
  [Nat]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)   # left button down on our own window
})
[void]$form.ShowDialog()
Write-Output $script:result
Write-Output ([Nat]::Log)
if ($script:result -notmatch 'Copy|Move|Link') { exit 4 }
exit 0
