# Pack the original Wisp artwork as transparent PNG resources in a Windows icon.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$source=[Drawing.Image]::FromFile((Join-Path $PSScriptRoot 'app-icon.png'))
$stream=[IO.MemoryStream]::new()
$writer=[IO.BinaryWriter]::new($stream)
try {
  $sizes=16,20,24,28,32,36,40,48,64,80,96,128,256
  $writer.Write([UInt16]0);$writer.Write([UInt16]1);$writer.Write([UInt16]$sizes.Count)
  $pos=6+16*$sizes.Count
  $icons=[Collections.Generic.List[byte[]]]::new()
  foreach ($n in $sizes){
    $b=[Drawing.Bitmap]::new($n,$n,[Drawing.Imaging.PixelFormat]::Format32bppPArgb)
    $g=[Drawing.Graphics]::FromImage($b)
    $data=[IO.MemoryStream]::new()
    try {
      $g.CompositingMode=[Drawing.Drawing2D.CompositingMode]::SourceCopy
      $g.PixelOffsetMode=[Drawing.Drawing2D.PixelOffsetMode]::HighQuality
      $g.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
      $g.DrawImage($source,[Drawing.Rectangle]::new(0,0,$n,$n))
      $b.Save($data,[Drawing.Imaging.ImageFormat]::Png)
      $bytes=$data.ToArray()
      $icons.Add($bytes)
      $writer.Write([byte]($n%256));$writer.Write([byte]($n%256));$writer.Write([UInt16]0)
      $writer.Write([UInt16]1);$writer.Write([UInt16]32)
      $writer.Write([UInt32]$bytes.Length);$writer.Write([UInt32]$pos)
      $pos+=$bytes.Length
    }finally{$data.Dispose();$g.Dispose();$b.Dispose()}
  }
  foreach($icon in $icons){$writer.Write([byte[]]$icon)}
  $writer.Flush()
  [IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'wisp.ico'),$stream.ToArray())
} finally {$writer.Dispose();$stream.Dispose();$source.Dispose()}

