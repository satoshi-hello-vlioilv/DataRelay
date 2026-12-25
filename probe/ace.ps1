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
 }catch{"  NG $_"}
"== Access.Application"
$acc=Get-ChildItem 'C:\Program Files\Microsoft Office','C:\Program Files (x86)\Microsoft Office' -Recurse -Filter MSACCESS.EXE -EA SilentlyContinue|select -First 1
"  $($acc.FullName)"
if($acc){
 $b=Prep 'tt'
 # 自動操作で起こせないランタイムは、ファイルを開いた形で起こしてから、そのファイルの名前でつかむ
 $db=$e.OpenDatabase("$d\tt.accdb");$db.Execute($ddl);$db.Close()
 foreach($k in 'HKCU:\Software\Microsoft\Office\16.0\Common\General','HKCU:\Software\Microsoft\Office\16.0\Registration','HKCU:\Software\Policies\Microsoft\Office\16.0\Access\Security'){New-Item -Force $k|Out-Null}
 Set-ItemProperty 'HKCU:\Software\Microsoft\Office\16.0\Common\General' ShownFirstRunOptin 1 -Type DWord
 Set-ItemProperty 'HKCU:\Software\Microsoft\Office\16.0\Registration' AcceptAllEulas 1 -Type DWord
 Set-ItemProperty 'HKCU:\Software\Policies\Microsoft\Office\16.0\Access\Security' VBAWarnings 1 -Type DWord
 $p=Start-Process $acc.FullName -ArgumentList '/runtime',"`"$d\tt.accdb`"" -PassThru
 $a=$null
 foreach($n in 1..12){[Threading.Thread]::Sleep(5000);"  $($n*5) 秒 窓=$($p.MainWindowTitle) 終了=$($p.HasExited)";$p.Refresh()
  if($n -lt 3){continue}
  $j=Start-Job -ArgumentList "$d\tt.accdb","$b\bulk.csv" {param($f,$csv);$a=[Runtime.InteropServices.Marshal]::BindToMoniker($f);"  つかめた 版=$($a.Version)"
   try{$a.DoCmd.TransferText(0,[Type]::Missing,'t',$csv,$true);'  TransferText 通った'}catch{"  TransferText NG $_"};'OK'}
  Wait-Job $j -Timeout 40|Out-Null;$o=Receive-Job $j 2>&1;$o;if($o -contains 'OK'){break}}
 try{Add-Type -AssemblyName System.Windows.Forms,System.Drawing;$s=[Windows.Forms.Screen]::PrimaryScreen.Bounds;$bm=New-Object Drawing.Bitmap $s.Width,$s.Height;[Drawing.Graphics]::FromImage($bm).CopyFromScreen(0,0,0,0,$bm.Size);$bm.Save("$env:RUNNER_TEMP\screen.png")}catch{"  画面 NG $_"}
 Get-Process MSACCESS -EA SilentlyContinue|Stop-Process -Force
 try{$db=$e.OpenDatabase("$d\tt.accdb");Show $db;$db.Close()}catch{"  読み NG $_"}
}
exit 0
