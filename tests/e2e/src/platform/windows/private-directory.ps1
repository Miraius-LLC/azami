$ErrorActionPreference = 'Stop'
$directory = $env:AZAMI_E2E_PRIVATE_ROOT
$identity = [Security.Principal.WindowsIdentity]::GetCurrent().User
$security = [Security.AccessControl.DirectorySecurity]::new()
$security.SetOwner($identity)
$security.SetAccessRuleProtection($true, $false)
$rule = [Security.AccessControl.FileSystemAccessRule]::new(
    $identity, 'FullControl', 'ContainerInherit,ObjectInherit', 'None', 'Allow'
)
$security.AddAccessRule($rule)
[IO.Directory]::SetAccessControl($directory, $security)
