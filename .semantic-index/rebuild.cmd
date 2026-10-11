@echo off
REM Incremental re-index of this workspace. Unchanged files are skipped.
REM Needs the embedding endpoint: E:\AI\eg2-index\serve_embed.bat
setlocal
set EG=E:\AI\eg2-index
"%EG%\.venv\Scripts\python.exe" "%EG%\egindex.py" build ^
  --root "%~dp0.." ^
  --db "%~dp0stet-v2.sqlite" ^
  --exclude spikes --exclude evidence --exclude pre-edit --prune
