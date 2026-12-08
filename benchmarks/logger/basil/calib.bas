' A linearisation table with interpolation, then a gain (in 1/256) and an offset for each channel.
Module calib

Const Curve(17) As Word = (0, 110, 224, 342, 464, 590, 720, 854, 992, 1134, 1280, 1430, 1584, 1742, 1904, 2070, 2240)
Const Gain(3) As Word = (256, 301, 187)
Const Offs(3) As Word = (0, 40, 500)

Public Function CalibApply(ByVal ch As Byte, ByVal x As Word) As Word
    Dim i As Byte
    Dim frac As Byte
    Dim lo As Word
    Dim y As Word
    i = Byte(x >> 6)
    frac = Byte(x And 63)
    lo = Curve(i)
    y = lo + (((Curve(i + 1) - lo) * frac) >> 6)
    Result = Word((LongWord(y) * Gain(ch)) >> 8) + Offs(ch)
End Function
