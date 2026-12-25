@echo off
setlocal DisableDelayedExpansion
py -3 -c "import sys; sys.exit(sys.version_info < (3, 8))" >nul 2>&1
if not errorlevel 1 goto use_py
python -c "import sys; sys.exit(sys.version_info < (3, 8))" >nul 2>&1
if not errorlevel 1 goto use_python
for /d %%D in ("%LocalAppData%\Programs\Python\Python3*" "%ProgramFiles%\Python3*") do (
    if exist "%%~fD\python.exe" (
        "%%~fD\python.exe" -c "import sys; sys.exit(sys.version_info < (3, 8))" >nul 2>&1
        if not errorlevel 1 (
            set "apkdev_python=%%~fD\python.exe"
            goto use_absolute
        )
    )
)
echo Python 3.8 or later is required. Install Python and enable the py launcher or add python to PATH. 1>&2
set "status=1"
goto finish

:use_absolute
"%apkdev_python%" -X utf8 -B "%~dp0apkdev.py" %*
goto completed

:use_py
py -3 -X utf8 -B "%~dp0apkdev.py" %*
goto completed

:use_python
python -X utf8 -B "%~dp0apkdev.py" %*

:completed
set "status=%errorlevel%"

:finish
if "%~1"=="" pause
exit /b %status%
