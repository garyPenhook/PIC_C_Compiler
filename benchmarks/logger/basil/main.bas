' A sensor data logger: sample, filter, linearise, watch for alarms, log, and every eighth tick send a frame and a line.
Program Logger
Device = 18F14Q41
Clock = 64
Config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF
Include "sensor"
Include "filter"
Include "calib"
Include "alarm"
Include "logbuf"
Include "frame"
Include "textfmt"

Volatile Dim res(12) As Word
Volatile Dim done As Byte
Dim now(3) As Word

Dim tick As Word
Dim frameSum As Word
Dim lineSum As Word
Dim mask As Byte
Dim i As Byte
Dim v As Word

frameSum = 0
lineSum = 0
mask = 0
SensorInit($ACE1)
FilterInit()
AlarmInit()
LogInit()

For tick = 0 To 399
    For i = 0 To 2
        v = SensorRead(i, tick)
        v = FilterStep(i, v)
        v = CalibApply(i, v)
        now(i) = v
        mask = AlarmUpdate(i, v)
        LogPut(tick, i, v)
    Next
    If (tick And 7) = 7 Then
        FrameBuild(now, mask)
        i = 0
        While i < frameLength
            frameSum = (frameSum << 3) + (frameSum >> 13) + frameBytes(i)
            Inc(i)
        Wend
        TextClear()
        For i = 0 To 2
            TextNumber(now(i))
            TextChar(44)
        Next
        TextNumber(tick)
        lineSum = lineSum Xor (TextSum() + lineSum)
    EndIf
Next

res(0) = frameSum
res(1) = lineSum
res(2) = alarmChanges
res(3) = LogDigest()
res(4) = Word(LogTotal())
res(5) = Word(LogTotal() >> 16)
res(6) = LogMin(0)
res(7) = LogMax(0)
res(8) = LogMin(1)
res(9) = LogMax(1)
res(10) = LogMin(2)
res(11) = LogMax(2)
done = 1
