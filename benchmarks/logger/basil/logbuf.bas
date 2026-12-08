' The last 32 records in a ring, and the extremes and total of everything ever logged.
Module logbuf

Dim ticks(32) As Word
Dim channels(32) As Byte
Dim values(32) As Word
Dim head As Byte
Dim lowest(3) As Word
Dim highest(3) As Word
Dim total As LongWord

Public Sub LogInit()
    Dim i As Byte
    head = 0
    total = 0
    For i = 0 To 31
        ticks(i) = 0
        channels(i) = 0
        values(i) = 0
    Next
    For i = 0 To 2
        lowest(i) = $FFFF
        highest(i) = 0
    Next
End Sub

Public Sub LogPut(ByVal tick As Word, ByVal ch As Byte, ByVal value As Word)
    ticks(head) = tick
    channels(head) = ch
    values(head) = value
    head = (head + 1) And 31
    If value < lowest(ch) Then
        lowest(ch) = value
    EndIf
    If value > highest(ch) Then
        highest(ch) = value
    EndIf
    total = total + value
End Sub

Public Function LogMin(ByVal ch As Byte) As Word
    Result = lowest(ch)
End Function

Public Function LogMax(ByVal ch As Byte) As Word
    Result = highest(ch)
End Function

Public Function LogTotal() As LongWord
    Result = total
End Function

Public Function LogDigest() As Word
    Dim d As Word
    Dim i As Byte
    d = 0
    For i = 0 To 31
        d = (d << 1) Or (d >> 15)
        d = d Xor (values(i) + ticks(i) + channels(i))
    Next
    Result = d
End Function
