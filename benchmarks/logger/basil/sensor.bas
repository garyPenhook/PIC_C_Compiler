' Three simulated 10-bit channels: a triangle wave of its own period plus noise, with an occasional spike.
Module sensor

Dim lfsr As Word

Public Sub SensorInit(ByVal seed As Word)
    lfsr = seed
End Sub

Function Noise() As Word
    Dim lowBit As Byte
    lowBit = Byte(lfsr And 1)
    lfsr = lfsr >> 1
    If lowBit <> 0 Then
        lfsr = lfsr Xor $B400
    EndIf
    Result = lfsr
End Function

Public Function SensorRead(ByVal ch As Byte, ByVal tick As Word) As Word
    Dim phase As Word
    Dim v As Word
    Dim n As Word
    phase = (tick << (ch + 3)) And 1023
    If phase < 512 Then
        v = phase
    Else
        v = 1023 - phase
    EndIf
    n = Noise()
    v = v + 200 + (n And 31)
    If (n And $3F00) = 0 Then
        v = 1023
    EndIf
    Result = v
End Function
