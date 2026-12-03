@echo off
if not "%~1"=="--build" goto configure
for %%P in ("%~2") do "%INERTIAL_CMAKE_EXE%" --build "%%~sP" %3 %4 %5 %6 %7 %8 %9
exit /b
:configure
"%INERTIAL_CMAKE_EXE%" %*
exit /b
