Option Explicit
Dim shell, fso, script, pythonw
Set shell = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
script = Replace(WScript.ScriptFullName, WScript.ScriptName, "publish_gui.pyw")
' Prefer the user's default Python 3.10.10, then Python 3.13, then PATH.
pythonw = "D:\Windows11SoftWare\python3.10\pythonw.exe"
If Not fso.FileExists(pythonw) Then pythonw = "C:\Users\Micro\AppData\Local\Programs\Python\Python313\pythonw.exe"
If Not fso.FileExists(pythonw) Then pythonw = "pythonw.exe"
shell.Run """" & pythonw & """ """ & script & """", 0, False
