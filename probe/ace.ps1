# 一時的な調べ: 本物の ACE・Access で、型の決まり方を確かめる（終わったら消す）
$ErrorActionPreference='Continue'
$d="$env:RUNNER_TEMP\p";New-Item -ItemType Directory -Force $d|Out-Null
$enc=[Text.Encoding]::GetEncoding(932)
$rows=@('text_num_first,date_only,date_time,whole,zero')
1..60|%{ $t= if($_ -le 40){"$_"}else{"A$_"}; $rows+="$t,2026-01-02,2026-01-02 03:04:05,$_,00$_" }
function Prep($n){$b="$d\$n";New-Item -ItemType Directory -Force "$b"|Out-Null
 [IO.File]::WriteAllText("$b\bulk.csv",($rows -join "`r`n")+"`r`n",$enc)
 [IO.File]::WriteAllText("$b\schema.ini",(@('[bulk.csv]','Format=CSVDelimited','ColNameHeader=True','CharacterSet=932','MaxScanRows=0','DateTimeFormat=yyyy-mm-dd hh:nn:ss','Col1="text_num_first" LongChar','Col2="date_only" DateTime','Col3="date_time" DateTime','Col4="whole" Long','Col5="zero" LongChar') -join "`r`n")+"`r`n",$enc)
 Copy-Item assets\empty.accdb "$d\$n.accdb";$b}
$ddl='CREATE TABLE [t] ([text_num_first] LONGTEXT,[date_only] DATETIME,[date_time] DATETIME,[whole] LONG,[zero] LONGTEXT)'
function Show($db){foreach($q in 'SELECT COUNT(*) FROM t','SELECT COUNT(text_num_first) FROM t','SELECT COUNT(date_only) FROM t','SELECT COUNT(date_time) FROM t','SELECT COUNT(whole) FROM t','SELECT zero FROM t WHERE whole=1'){try{$r=$db.OpenRecordset($q);"  $q = $($r.Fields.Item(0).Value)";$r.Close()}catch{"  $q NG $_"}}
 foreach($x in $db.TableDefs){if($x.Name -notlike 'MSys*' -and $x.Name -ne 't'){"  表: $($x.Name) rows=$($x.RecordCount)";$r=$db.OpenRecordset("SELECT TOP 4 * FROM [$($x.Name)]");while(-not $r.EOF){'   '+((0..($r.Fields.Count-1)|%{$r.Fields.Item($_).Value}) -join ' | ');$r.MoveNext()};$r.Close()}}}
"== DAO.DBEngine.120"
try{$e=New-Object -ComObject DAO.DBEngine.120;"  版 $($e.Version)"
 $b=Prep 'isam';$db=$e.OpenDatabase("$d\isam.accdb");$db.Execute($ddl,128)
 try{$db.Execute("INSERT INTO [t] SELECT * FROM [Text;DATABASE=$b;HDR=Yes].[bulk#csv]",128);'  INSERT … [Text;] 通った'}catch{"  INSERT NG $_"}
 Show $db;$db.Close()}catch{"  NG $_"}
"== Access.Application"
$acc=Get-ChildItem 'C:\Program Files\Microsoft Office','C:\Program Files (x86)\Microsoft Office' -Recurse -Filter MSACCESS.EXE -EA SilentlyContinue|select -First 1
"  $($acc.FullName)"
if($acc){
 $b=Prep 'tt'
 $job=Start-Job -ArgumentList $d,$b,$ddl,$acc.FullName {param($d,$b,$ddl,$exe)
  try{$a=New-Object -ComObject Access.Application;"  起こせた"}catch{"  New-Object NG $_"
   Start-Process $exe -ArgumentList '/runtime',"`"$d\tt.accdb`"";Start-Sleep 25
   try{$a=[Runtime.InteropServices.Marshal]::GetActiveObject('Access.Application')}catch{"  GetActiveObject NG $_"}}
  "  版 $($a.Version)"
  try{$a.OpenCurrentDatabase("$d\tt.accdb")}catch{"  open: $_"}
  $db=$a.CurrentDb();$db.Execute($ddl);"  表を作った"
  try{$a.DoCmd.TransferText(0,[DBNull]::Value,'t',"$b\bulk.csv",$true);"  TransferText 通った"}catch{"  TransferText NG $_"}
  $db.Close();$a.CloseCurrentDatabase();"  閉じた"}
 Wait-Job $job -Timeout 240|Out-Null;Receive-Job $job;"  job $($job.State)"
 Get-Process MSACCESS -EA SilentlyContinue|Stop-Process -Force
 try{$db=$e.OpenDatabase("$d\tt.accdb");Show $db;$db.Close()}catch{"  読み NG $_"}
}
exit 0
