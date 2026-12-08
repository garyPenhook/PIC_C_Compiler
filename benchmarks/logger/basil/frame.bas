' 7E, sequence, three values (high byte first), mask, CRC-8 (polynomial 07h); 7E and 7D inside are escaped.
Module frame

Public Dim frameBytes(24) As Byte
Public Dim frameLength As Byte
Dim sequence As Byte
Dim crc As Byte

Sub Raw(ByVal b As Byte)
    frameBytes(frameLength) = b
    Inc(frameLength)
End Sub

Sub Put(ByVal b As Byte)
    Dim i As Byte
    crc = crc Xor b
    For i = 0 To 7
        If (crc And $80) <> 0 Then
            crc = (crc << 1) Xor $07
        Else
            crc = crc << 1
        EndIf
    Next
    If b = $7E Or b = $7D Then
        Raw($7D)
        b = b Xor $20
    EndIf
    Raw(b)
End Sub

Public Sub FrameBuild(ByRef values() As Word, ByVal mask As Byte)
    Dim i As Byte
    Dim check As Byte
    frameLength = 0
    crc = 0
    Raw($7E)
    Put(sequence)
    Inc(sequence)
    For i = 0 To 2
        Put(Byte(values(i) >> 8))
        Put(Byte(values(i)))
    Next
    Put(mask)
    check = crc
    Put(check)
End Sub
