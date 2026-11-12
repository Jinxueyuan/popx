$t = [Console]::In.ReadToEnd().TrimEnd("`r", "`n")
if ($t.Length -gt 0) {
  [Console]::Out.Write((-join $t.ToCharArray()[($t.Length - 1)..0]))
}
