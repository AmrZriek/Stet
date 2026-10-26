@echo off
REM Rebuild the shared Stet corpus through the harness registry (canonical path).
REM Registry/root/db: E:\AI\Harness\tools\semantic_corpora.py (entry: stet).
REM Needs the embedding endpoint on 127.0.0.1:8099 (harnesses auto-start it).
setlocal
set PY=E:\AI\eg2-index\.venv\Scripts\python.exe
"%PY%" -B E:\AI\Harness\tools\build_corpora.py stet
