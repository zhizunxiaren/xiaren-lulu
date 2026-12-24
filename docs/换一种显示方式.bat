@echo off
cd /d "%~dp0"
set WGPU_VULKAN_SWAPCHAIN_KIND=dxgi-hwnd
start "" lulu.exe
