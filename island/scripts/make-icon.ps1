$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$source = [Drawing.Bitmap]::FromFile("$root\goat.png")

function Export-GoatPng([int]$size) {
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $stream = [IO.MemoryStream]::new()
    try {
        $graphics.InterpolationMode = 'HighQualityBicubic'
        $graphics.PixelOffsetMode = 'HighQuality'
        $graphics.DrawImage($source, 0, 0, $size, $size)
        $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
        return ,$stream.ToArray()
    } finally {
        $stream.Dispose()
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

try {
    $sizes = 16,20,24,32,40,48,64,96,128,256
    $frames = @{}
    foreach ($size in $sizes) { $frames[$size] = Export-GoatPng $size }
    $ico = [IO.MemoryStream]::new()
    $writer = [IO.BinaryWriter]::new($ico)
    try {
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]$sizes.Count)
        $offset = 6 + 16 * $sizes.Count
        foreach ($size in $sizes) {
            # ICO encodes a 256-pixel side as zero.
            $side = $size % 256
            $writer.Write([byte[]]@($side,$side,0,0,1,0,32,0))
            $writer.Write([uint32]$frames[$size].Length)
            $writer.Write([uint32]$offset)
            $offset += $frames[$size].Length
        }
        foreach ($size in $sizes) { $writer.Write([byte[]]$frames[$size]) }
        foreach ($dir in 'crates\shell','island') {
            [IO.File]::WriteAllBytes("$root\$dir\res\goat.ico", $ico.ToArray())
        }
    } finally {
        $writer.Dispose()
        $ico.Dispose()
    }
    foreach ($dir in 'content','store') {
        foreach ($file in Get-ChildItem "$root\island\package\$dir\Assets" -Filter '*.png') {
            $original = [Drawing.Image]::FromFile($file.FullName)
            $size = $original.Width
            $original.Dispose()
            [IO.File]::WriteAllBytes($file.FullName, (Export-GoatPng $size))
        }
    }
} finally {
    $source.Dispose()
}
