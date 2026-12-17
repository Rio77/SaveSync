Add-Type -AssemblyName System.Drawing
$im=[Drawing.Image]::FromFile("$pwd/assets/steamdeck-sync-logo.png")
$icons=@()
foreach($n in 16,24,32,48,64,128,256){
 $b=[Drawing.Bitmap]::new($n,$n)
 $g=[Drawing.Graphics]::FromImage($b)
 $g.InterpolationMode='HighQualityBicubic'
 $g.SetClip([Drawing.Rectangle]::new(0,[int]($n*0.096),$n,[int]($n*0.812)))
 $g.DrawImage($im,[Drawing.Rectangle]::new(0,0,$n,$n),0,3,1256,1256,[Drawing.GraphicsUnit]::Pixel)
 $m=[IO.MemoryStream]::new()
 $b.Save($m,[Drawing.Imaging.ImageFormat]::Png)
 $icons+=,$m.ToArray()
 if($n -eq 256){[IO.File]::WriteAllBytes("$pwd/assets/icon_256.png",$m.ToArray())}
 $g.Dispose();$b.Dispose();$m.Dispose()
}
$f=[IO.BinaryWriter]::new([IO.File]::Create("$pwd/assets/icon.ico"))
$f.Write([byte[]](0,0,1,0,7,0));$off=118;$i=0
foreach($n in 16,24,32,48,64,128,0){
 $f.Write([byte[]]($n,$n,0,0,1,0,32,0));$f.Write([int]$icons[$i].Length);$f.Write([int]$off);$off+=$icons[$i++].Length
}
foreach($a in $icons){$f.Write([byte[]]$a)}
$f.Close()
$b=[Drawing.Bitmap]::new(128,128);$g=[Drawing.Graphics]::FromImage($b);$g.InterpolationMode='HighQualityBicubic'
$g.DrawImage($im,[Drawing.Rectangle]::new(0,33,128,62),0,379,1256,608,[Drawing.GraphicsUnit]::Pixel)
$g.CompositingMode='SourceCopy'
$g.FillRectangle([Drawing.Brushes]::Transparent,0,86,104,10)
$m=[IO.MemoryStream]::new();$b.Save($m,[Drawing.Imaging.ImageFormat]::Png)
Set-Content decky-plugin/src/logo.ts -Encoding ascii -Value ('export default "data:image/png;base64,'+[Convert]::ToBase64String($m.ToArray())+'";')
$g.Dispose();$im.Dispose();$m.Dispose();$b.Dispose()
