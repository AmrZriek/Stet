@echo off
REM ===========================================================================
REM  Semantic search over this workspace (Stet v2).
REM
REM    search.cmd "where is the privacy suppression flag set"
REM    search.cmd "phase 5 package deliverables" --task search --top 5
REM    search.cmd "guard rejects hallucinated spans" --task code --json
REM
REM  Reads: .semantic-index\stet-v2.sqlite
REM  Needs: the local embedding endpoint, started once with
REM         E:\AI\eg2-index\serve_embed.bat   (http://127.0.0.1:8099)
REM  Tasks: search (default) | qa | fact | code | classification | clustering | similarity
REM ===========================================================================
setlocal
set EG=E:\AI\eg2-index
if not exist "%EG%\egindex.py" (
  echo Missing toolkit: %EG%\egindex.py
  exit /b 1
)
"%EG%\.venv\Scripts\python.exe" "%EG%\egindex.py" search --db "%~dp0stet-v2.sqlite" %*
