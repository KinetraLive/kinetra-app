# Prints the Control API token of a stable-channel Kinetra (keychain service "Kinetra") to
# stdout, for driver.mjs, which reads it into memory. Never run it where the output is shown or
# logged. Exit 1 when there is no token (Control API never switched on).
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Soak -Name Cred -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("advapi32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
public static extern bool CredReadW(string target, int type, int flags, out System.IntPtr cred);
[System.Runtime.InteropServices.DllImport("advapi32.dll")]
public static extern void CredFree(System.IntPtr cred);
'@
$ptr = [IntPtr]::Zero
# keyring's Windows store: a generic credential named "<account>.<service>", UTF-16 blob.
if (-not [Soak.Cred]::CredReadW('secret:control-api-token.Kinetra', 1, 0, [ref]$ptr)) { exit 1 }
try {
  # CREDENTIALW: Flags, Type, TargetName, Comment, LastWritten (8), CredentialBlobSize, CredentialBlob
  $off = 4 + 4 + [IntPtr]::Size + [IntPtr]::Size + 8
  $size = [Runtime.InteropServices.Marshal]::ReadInt32($ptr, $off)
  $blob = [Runtime.InteropServices.Marshal]::ReadIntPtr($ptr, $off + [IntPtr]::Size)
  [Console]::Out.Write([Runtime.InteropServices.Marshal]::PtrToStringUni($blob, $size / 2))
} finally { [Soak.Cred]::CredFree($ptr) }
