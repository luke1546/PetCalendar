# Reads the main window the way a screen reader does (MSAA), and prints its parts as JSON.
# -Do uses the first part with that name; -Hit names the part at a point of the window.
param([long]$Window, [string]$Do = '', [int]$HitX = -1, [int]$HitY = -1)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
Add-Type -ReferencedAssemblies Accessibility -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using Accessibility;
public static class Reader {
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint id, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object found);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    static object Try(Func<object> read) { try { return read(); } catch (Exception) { return null; } }
    public static List<object[]> Read(long window, string use, int hitX, int hitY) {
        SetProcessDPIAware();
        var iid = typeof(IAccessible).GUID; object found;
        Marshal.ThrowExceptionForHR(AccessibleObjectFromWindow(new IntPtr(window), 0xFFFFFFFC, ref iid, out found));
        var root = (IAccessible)found; var list = new List<object[]>();
        list.Add(new object[] { root.get_accName(0), root.get_accRole(0), 0, null, null, null });
        int count = root.accChildCount;
        for (int i = 1; i <= count; i++) {
            int n = i; object child = Try(() => root.get_accChild(n)); int x = 0, y = 0, w = 0, h = 0;
            try { root.accLocation(out x, out y, out w, out h, n); } catch (Exception) { }
            string name = (child is IAccessible ? Try(() => ((IAccessible)child).get_accName(0)) : Try(() => root.get_accName(n))) as string;
            list.Add(new object[] { name, Try(() => root.get_accRole(n)), Try(() => root.get_accState(n)), Try(() => root.get_accValue(n)), Try(() => root.get_accDefaultAction(n)), new[] { x, y, w, h } });
            if (use != "" && name == use) { root.accDoDefaultAction(n); use = ""; }
        }
        if (hitX >= 0) {
            int x, y, w, h; root.accLocation(out x, out y, out w, out h, 0);
            object at = root.accHitTest(x + hitX, y + hitY);
            list.Add(new object[] { "hit", at is int ? list[(int)at][0] : null, 0, null, null, null });
        }
        return list;
    }
}
'@
$parts = [Reader]::Read($Window, $Do, $HitX, $HitY) | ForEach-Object { [ordered]@{ name = $_[0]; role = $_[1]; state = $_[2]; value = $_[3]; does = $_[4]; rect = $_[5] } }
ConvertTo-Json @($parts) -Compress -Depth 4
