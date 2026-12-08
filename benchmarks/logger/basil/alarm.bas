' One alarm a channel, with hysteresis and a debounce of three samples. The mask is shown on port C.
Module alarm

Const HighAt(3) As Word = (700, 900, 1000)
Const LowAt(3) As Word = (600, 780, 920)

Dim count(3) As Byte
Dim mask As Byte
Public Dim alarmChanges As Word

Public Sub AlarmInit()
    Dim i As Byte
    For i = 0 To 2
        count(i) = 0
    Next
    mask = 0
    alarmChanges = 0
    ANSELC = 0
    TRISC = $F8
    LATC = 0
End Sub

Public Function AlarmUpdate(ByVal ch As Byte, ByVal value As Word) As Byte
    Dim bt As Byte
    Dim want As Byte
    bt = 1 << ch
    want = 0
    If (mask And bt) <> 0 Then
        If value < LowAt(ch) Then
            want = 1
        EndIf
    Else
        If value > HighAt(ch) Then
            want = 1
        EndIf
    EndIf
    If want <> 0 Then
        Inc(count(ch))
        If count(ch) = 3 Then
            mask = mask Xor bt
            count(ch) = 0
            Inc(alarmChanges)
            LATC = mask
        EndIf
    Else
        count(ch) = 0
    EndIf
    Result = mask
End Function
