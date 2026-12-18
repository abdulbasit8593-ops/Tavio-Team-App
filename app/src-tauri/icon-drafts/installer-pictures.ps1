# Draws the two pictures the installer shows on its own pages, from the app icon (icons/icon.png):
#   icons/installer-sidebar.bmp   164 x 314, the tall picture on the installer's first and last page
#   icons/installer-header.bmp    150 x 57, the small picture at the top of its other pages
# The installer wants plain 24-bit BMP files. Run it again after the icon changes, in the folder `app`:
#   powershell -NoProfile -ExecutionPolicy Bypass -File src-tauri/icon-drafts/installer-pictures.ps1
# tauri.conf.json names the two files (bundle > windows > nsis); the next build of the installer carries them.
Add-Type -AssemblyName System.Drawing
$icons = Join-Path (Split-Path -Parent $PSScriptRoot) 'icons'
$icon = [System.Drawing.Image]::FromFile((Join-Path $icons 'icon.png'))

function New-Picture([int]$w, [int]$h, [string]$back, [scriptblock]$draw, [string]$name) {
  $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.Clear([System.Drawing.ColorTranslator]::FromHtml($back))
  & $draw $g
  $g.Dispose()
  $bmp.Save((Join-Path $icons $name), [System.Drawing.Imaging.ImageFormat]::Bmp)
  $bmp.Dispose()
}

# the tall picture: the icon's own dark colour all over, the icon near the top, the icon's two lines near the bottom
New-Picture 164 314 '#15191b' {
  param($g)
  $g.DrawImage($icon, 20, 34, 124, 124)
  $grey = New-Object System.Drawing.SolidBrush([System.Drawing.ColorTranslator]::FromHtml('#2c3337'))
  $orange = New-Object System.Drawing.SolidBrush([System.Drawing.ColorTranslator]::FromHtml('#CF6116'))
  $g.FillRectangle($grey, 32, 282, 100, 4)
  $g.FillRectangle($orange, 32, 282, 40, 4)
} 'installer-sidebar.bmp'

# the small picture: white like the top of the installer's pages, the icon at its left
New-Picture 150 57 '#ffffff' {
  param($g)
  $g.DrawImage($icon, 8, 5, 47, 47)
} 'installer-header.bmp'

$icon.Dispose()
Write-Output 'Wrote icons/installer-sidebar.bmp and icons/installer-header.bmp.'
