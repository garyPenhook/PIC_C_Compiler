' A line of text: decimal numbers without leading zeros, and a position-weighted checksum of the line.
Module textfmt

Dim text(24) As Byte
Dim textLength As Byte

Public Sub TextClear()
    textLength = 0
End Sub

Public Sub TextChar(ByVal c As Byte)
    If textLength < 24 Then
        text(textLength) = c
        Inc(textLength)
    EndIf
End Sub

Public Sub TextNumber(ByVal v As Word)
    Dim digits(5) As Byte
    Dim n As Byte
    n = 0
    Repeat
        digits(n) = 48 + Byte(v Mod 10)
        Inc(n)
        v = v / 10
    Until v = 0
    While n <> 0
        Dec(n)
        TextChar(digits(n))
    Wend
End Sub

Public Function TextSum() As Word
    Dim s As Word
    Dim i As Byte
    s = 0
    i = 0
    While i < textLength
        s = s * 31 + text(i)
        Inc(i)
    Wend
    Result = s
End Function
