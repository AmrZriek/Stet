@echo off
REM ===========================================================================
REM  Semantic search over the shared Stet corpus.
REM
REM    search.cmd "where is the privacy suppression flag set"
REM    search.cmd "phase 5 package deliverables" --task search --top 5
REM    search.cmd "guard rejects hallucinated spans" --task code --json
REM
REM  Corpus: stet -> D:/Projects/Software/Stet
REM  Database: E:\AI\eg2-index\indexes\stet.sqlite
REM  Registry: E:\AI\Harness\tools\semantic_corpora.py
REM  Tasks: search (default) | qa | fact | code | classification | clustering | similarity
REM ===========================================================================
semsearch %* -c stet
