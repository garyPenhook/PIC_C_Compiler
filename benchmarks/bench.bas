' The same program as bench.c, in Basil: sixteen independent pieces of firmware-style work, each leaving one 32-bit
' result in Res(). The widths of every operation are written out, as in the C, so both leave the same results.
Program Bench
Device = 18F27Q10
Clock = 64
Config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF, LVP = ON

Dim Res(16) As LongWord
Dim Buf(256) As Byte
Dim W(64) As Word
Dim Seed As LongWord = 2463534242

' ---- the sine table: 255 * sin(90 degrees * i / 64), i = 0..64, in program memory ----
Const SinQ(65) As Byte = (0, 6, 13, 19, 25, 31, 37, 44, 50, 56, 62, 68, 74, 80, 86, 92, 98, 103, 109, 115, 120, 126, 131, 136, 142, 147, 152, 157, 162, 167, 171, 176, 180, 185, 189, 193, 197, 201, 205, 208, 212, 215, 219, 222, 225, 228, 231, 233, 236, 238, 240, 242, 244, 246, 247, 249, 250, 251, 252, 253, 254, 254, 255, 255, 255)

' ---- the base64 alphabet, in program memory ----
Const B64(64) As Byte = (65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 43, 47)

' the pattern the text search looks for: "abca"
Const Pat(4) As Byte = (97, 98, 99, 97)

Const Gaps(4) As Byte = (40, 13, 4, 1)

Function NextRnd() As LongWord
    Dim x As LongWord
    x = Seed
    x = x Xor (x << 13)
    x = x Xor (x >> 17)
    x = x Xor (x << 5)
    Seed = x
    Result = x
End Function

Sub FillBuf(ByRef p() As Byte, ByVal n As Word)
    Dim i As Word
    For i = 0 To n - 1
        p(i) = Byte(NextRnd() >> 11)
    Next
End Sub

' 1. CRC-16/CCITT, table driven
Dim CrcT(256) As Word

Sub Crc16Init()
    Dim i As Word
    Dim c As Word
    Dim j As Byte
    For i = 0 To 255
        c = i << 8
        For j = 0 To 7
            If (c And $8000) <> 0 Then
                c = (c << 1) Xor $1021
            Else
                c = c << 1
            EndIf
        Next
        CrcT(i) = c
    Next
End Sub

Function Crc16(ByRef p() As Byte, ByVal n As Word) As Word
    Dim c As Word
    Dim i As Word
    c = $FFFF
    For i = 0 To n - 1
        c = (c << 8) Xor CrcT(Byte((c >> 8) Xor p(i)))
    Next
    Result = c
End Function

' 2. CRC-32, bit by bit
Function Crc32(ByRef p() As Byte, ByVal n As Word) As LongWord
    Dim c As LongWord
    Dim i As Word
    Dim j As Byte
    c = $FFFFFFFF
    For i = 0 To n - 1
        c = c Xor LongWord(p(i))
        For j = 0 To 7
            If (c And 1) <> 0 Then
                c = (c >> 1) Xor $EDB88320
            Else
                c = c >> 1
            EndIf
        Next
    Next
    Result = Not c
End Function

' 3. FNV-1a, 32 bits
Function Fnv1a(ByRef p() As Byte, ByVal n As Word) As LongWord
    Dim h As LongWord
    Dim i As Word
    h = 2166136261
    For i = 0 To n - 1
        h = h Xor LongWord(p(i))
        h = h * 16777619
    Next
    Result = h
End Function

' 4. Adler-32
Function Adler32(ByRef p() As Byte, ByVal n As Word) As LongWord
    Dim a As LongWord
    Dim b As LongWord
    Dim i As Word
    a = 1
    b = 0
    For i = 0 To n - 1
        a = (a + LongWord(p(i))) Mod 65521
        b = (b + a) Mod 65521
    Next
    Result = (b << 16) Or a
End Function

' 5. integer square root of 32-bit values
Function ISqrt(ByVal x As LongWord) As Word
    Dim r As LongWord
    Dim bt As LongWord
    r = 0
    bt = $40000000
    While bt > x
        bt = bt >> 2
    Wend
    While bt <> 0
        If x >= r + bt Then
            x = x - (r + bt)
            r = (r >> 1) + bt
        Else
            r = r >> 1
        EndIf
        bt = bt >> 2
    Wend
    Result = Word(r)
End Function

' 6. insertion sort and Shell sort of 16-bit values
Sub Insertion(ByVal n As Byte)
    Dim i As Byte
    Dim j As Byte
    Dim v As Word
    For i = 1 To n - 1
        v = W(i)
        j = i
        While (j > 0) And (W(j - 1) > v)
            W(j) = W(j - 1)
            j = j - 1
        Wend
        W(j) = v
    Next
End Sub

Sub ShellSort(ByVal n As Byte)
    Dim g As Byte
    Dim i As Byte
    Dim j As Byte
    Dim gap As Byte
    Dim v As Word
    For g = 0 To 3
        gap = Gaps(g)
        For i = gap To n - 1
            v = W(i)
            j = i
            While (j >= gap) And (W(j - gap) > v)
                W(j) = W(j - gap)
                j = j - gap
            Wend
            W(j) = v
        Next
    Next
End Sub

Function SortedSum(ByVal n As Byte) As LongWord
    Dim s As LongWord
    Dim i As Byte
    Dim ok As Byte
    s = 0
    ok = 1
    For i = 0 To n - 1
        s = s + LongWord(W(i)) * LongWord(i + 1)
        If (i > 0) And (W(i - 1) > W(i)) Then
            ok = 0
        EndIf
    Next
    If ok = 0 Then
        Result = s Xor $FFFFFFFF
    Else
        Result = s
    EndIf
End Function

' 7. 6 x 6 matrix product, 16-bit elements, 32-bit sums
Dim Ma(36) As Word
Dim Mb(36) As Word
Dim Mc(36) As LongWord

Function MatrixTest() As LongWord
    Dim i As Byte
    Dim j As Byte
    Dim k As Byte
    Dim acc As LongWord
    Dim x As LongWord
    x = 0
    For i = 0 To 35
        Ma(i) = Word(NextRnd() >> 24)
        Mb(i) = Word(NextRnd() >> 24)
    Next
    For i = 0 To 5
        For j = 0 To 5
            acc = 0
            For k = 0 To 5
                acc = acc + LongWord(Ma(i * 6 + k)) * LongWord(Mb(k * 6 + j))
            Next
            Mc(i * 6 + j) = acc
        Next
    Next
    For i = 0 To 35
        x = ((x << 1) Or (x >> 31)) Xor Mc(i)
    Next
    Result = x
End Function

' 8. decimal conversion both ways
Dim Txt(12) As Byte

Function U32ToA(ByVal v As LongWord, ByRef o() As Byte) As Byte
    Dim n As Byte
    Dim i As Byte
    Dim tmp(10) As Byte
    n = 0
    Repeat
        tmp(n) = Byte(v Mod 10) + 48
        n = n + 1
        v = v / 10
    Until v = 0
    For i = 0 To n - 1
        o(i) = tmp(n - 1 - i)
    Next
    o(n) = 0
    Result = n
End Function

Function AToU32(ByRef s() As Byte) As LongWord
    Dim v As LongWord
    Dim i As Byte
    v = 0
    i = 0
    While s(i) <> 0
        v = v * 10 + LongWord(s(i) - 48)
        i = i + 1
    Wend
    Result = v
End Function

Function DecimalTest() As LongWord
    Dim k As Byte
    Dim n As Byte
    Dim i As Byte
    Dim v As LongWord
    Dim sum As LongWord
    sum = 0
    For k = 0 To 23
        v = NextRnd() >> (k Mod 20)
        n = U32ToA(v, Txt)
        For i = 0 To n - 1
            sum = sum + Txt(i)
        Next
        If AToU32(Txt) <> v Then
            sum = sum + 1000000
        EndIf
        sum = sum + n
    Next
    Result = sum
End Function

' 9. base64 of 63 bytes
Dim B64Out(88) As Byte

Function Base64Test() As LongWord
    Dim i As Byte
    Dim o As Byte
    Dim a As LongWord
    Dim s As LongWord
    o = 0
    s = 0
    FillBuf(Buf, 63)
    For i = 0 To 62 Step 3
        a = (LongWord(Buf(i)) << 16) Or (LongWord(Buf(i + 1)) << 8) Or LongWord(Buf(i + 2))
        B64Out(o) = B64(Byte(a >> 18) And 63)
        o = o + 1
        B64Out(o) = B64(Byte(a >> 12) And 63)
        o = o + 1
        B64Out(o) = B64(Byte(a >> 6) And 63)
        o = o + 1
        B64Out(o) = B64(Byte(a) And 63)
        o = o + 1
    Next
    For i = 0 To o - 1
        s = s + LongWord(B64Out(i)) * LongWord(i + 1)
    Next
    Result = s
End Function

' 10. sieve of Eratosthenes up to 400
Dim Flags(400) As Byte

Function SieveTest() As Word
    Dim i As Word
    Dim j As Word
    Dim count As Word
    count = 0
    For i = 0 To 399
        Flags(i) = 1
    Next
    For i = 2 To 399
        If Flags(i) <> 0 Then
            count = count + 1
            j = i + i
            While j < 400
                Flags(j) = 0
                j = j + i
            Wend
        EndIf
    Next
    Result = count
End Function

' 11. bit twiddling on 16-bit words
Function BitTest() As LongWord
    Dim i As Byte
    Dim j As Byte
    Dim x As Word
    Dim r As Word
    Dim c As Word
    Dim t As Word
    Dim s As LongWord
    s = 0
    For i = 0 To 63
        x = Word(NextRnd() >> 16)
        c = 0
        r = 0
        For j = 0 To 15
            If (x And (Word(1) << j)) <> 0 Then
                c = c + 1
            EndIf
            r = r << 1
            If (x And (Word(1) << j)) <> 0 Then
                r = r Or 1
            EndIf
        Next
        t = c + r + ((x << 3) Or (x >> 13))
        s = s + t
        s = s Xor (LongWord(x) << (i And 7))
    Next
    Result = s
End Function

' 12. a frame parser: 0xA5, length, type, payload, CRC-8 of length, type and payload
Function Crc8(ByVal c As Byte, ByVal b As Byte) As Byte
    Dim j As Byte
    c = c Xor b
    For j = 0 To 7
        If (c And $80) <> 0 Then
            c = (c << 1) Xor $07
        Else
            c = c << 1
        EndIf
    Next
    Result = c
End Function

Dim Stream(128) As Byte

Function BuildStream() As Word
    Dim f As Byte
    Dim i As Byte
    Dim flen As Byte
    Dim ftype As Byte
    Dim c As Byte
    Dim n As Word
    n = 0
    For f = 0 To 9
        flen = 1 + (f And 3)
        ftype = f And 3
        Stream(n) = $A5
        n = n + 1
        Stream(n) = flen
        n = n + 1
        Stream(n) = ftype
        n = n + 1
        c = Crc8(Crc8(0, flen), ftype)
        For i = 0 To flen - 1
            Stream(n) = Byte(NextRnd() >> 20)
            c = Crc8(c, Stream(n))
            n = n + 1
        Next
        If f = 6 Then
            c = c Xor $55
        EndIf
        Stream(n) = c
        n = n + 1
    Next
    Result = n
End Function

Function ParseStream(ByVal n As Word) As LongWord
    Dim state As Byte
    Dim flen As Byte
    Dim ftype As Byte
    Dim got As Byte
    Dim c As Byte
    Dim b As Byte
    Dim good As Byte
    Dim bad As Byte
    Dim mx As Byte
    Dim i As Word
    Dim accAdd As Word
    Dim accXor As Word
    Dim cnt As Word
    Dim t As Word
    Dim pay(4) As Byte
    state = 0
    flen = 0
    ftype = 0
    got = 0
    c = 0
    good = 0
    bad = 0
    mx = 0
    accAdd = 0
    accXor = 0
    cnt = 0
    For i = 0 To n - 1
        b = Stream(i)
        Select state
            Case 0
                If b = $A5 Then
                    state = 1
                EndIf
            Case 1
                flen = b
                c = Crc8(0, b)
                If (flen >= 1) And (flen <= 4) Then
                    state = 2
                Else
                    state = 0
                EndIf
            Case 2
                ftype = b
                c = Crc8(c, b)
                got = 0
                state = 3
            Case 3
                pay(got) = b
                c = Crc8(c, b)
                got = got + 1
                If got = flen Then
                    state = 4
                EndIf
            Else
                If b = c Then
                    good = good + 1
                    Select ftype
                        Case 0
                            accAdd = accAdd + pay(0)
                        Case 1
                            accXor = accXor Xor (Word(pay(0)) Or (Word(pay(1)) << 8))
                        Case 2
                            cnt = cnt + flen
                        Else
                            If pay(0) > mx Then
                                mx = pay(0)
                            EndIf
                    EndSelect
                Else
                    bad = bad + 1
                EndIf
                state = 0
        EndSelect
    Next
    t = accAdd + accXor + cnt + mx
    Result = (LongWord(good) << 24) Or (LongWord(bad) << 16) Or LongWord(t)
End Function

' 13. a ring buffer
Structure TQueue
    Data(16) As Byte
    Head As Byte
    Tail As Byte
    Count As Byte
End Structure

Dim Q As TQueue

Function QPush(ByRef p As TQueue, ByVal v As Byte) As Byte
    If p.Count = 16 Then
        Result = 0
        Exit
    EndIf
    p.Data(p.Head) = v
    p.Head = (p.Head + 1) And 15
    p.Count = p.Count + 1
    Result = 1
End Function

Function QPop(ByRef p As TQueue, ByRef v As Byte) As Byte
    If p.Count = 0 Then
        Result = 0
        Exit
    EndIf
    v = p.Data(p.Tail)
    p.Tail = (p.Tail + 1) And 15
    p.Count = p.Count - 1
    Result = 1
End Function

Function RingTest() As LongWord
    Dim i As Word
    Dim v As Byte
    Dim r As Byte
    Dim s As LongWord
    s = 0
    Q.Head = 0
    Q.Tail = 0
    Q.Count = 0
    For i = 0 To 299
        r = Byte(NextRnd() >> 16)
        If (r And 1) <> 0 Then
            If QPush(Q, r) = 0 Then
                s = s + 7
            EndIf
        Else
            If QPop(Q, v) <> 0 Then
                s = s + LongWord(v) * LongWord(i And 15)
            Else
                s = s + 3
            EndIf
        EndIf
    Next
    Result = s + Q.Count
End Function

' 14. 32-bit division: the Collatz walk and Euclid's algorithm
Function DivTest() As LongWord
    Dim n As LongWord
    Dim steps As LongWord
    Dim total As LongWord
    Dim a As LongWord
    Dim b As LongWord
    Dim t As LongWord
    Dim k As Byte
    total = 0
    For k = 1 To 40
        n = k
        steps = 0
        While n <> 1
            If (n Mod 2) = 0 Then
                n = n / 2
            Else
                n = 3 * n + 1
            EndIf
            steps = steps + 1
        Wend
        total = total + steps
    Next
    For k = 0 To 39
        a = NextRnd() >> 16
        b = (NextRnd() >> 16) Or 1
        While b <> 0
            t = a Mod b
            a = b
            b = t
        Wend
        total = total + a
    Next
    Result = total
End Function

' 15. a sine from the table, interpolated, over a full turn of 1024 steps
Function SinMag(ByVal a As Word) As Word
    Dim r As Word
    Dim i As Byte
    Dim f As Byte
    Dim nx As Byte
    r = a And 255
    If ((a >> 8) And 1) <> 0 Then
        r = 256 - r
    EndIf
    i = Byte(r >> 2)
    f = Byte(r And 3)
    If i < 64 Then
        nx = SinQ(i + 1)
    Else
        nx = SinQ(64)
    EndIf
    Result = Word(SinQ(i)) * 4 + Word(nx - SinQ(i)) * f
End Function

Function SineTest() As LongWord
    Dim a As Word
    Dim pos As LongWord
    Dim neg As LongWord
    pos = 0
    neg = 0
    For a = 0 To 1023 Step 5
        If ((a >> 9) And 1) <> 0 Then
            neg = neg + SinMag(a)
        Else
            pos = pos + SinMag(a)
        EndIf
    Next
    Result = pos + neg * 3
End Function

' 16. count the places a four-byte pattern occurs in 200 bytes of text
Function SearchTest() As LongWord
    Dim i As Word
    Dim j As Byte
    Dim ok As Byte
    Dim hits As LongWord
    Dim first As LongWord
    hits = 0
    first = 0
    For i = 0 To 199
        Buf(i) = Byte(97 + (NextRnd() >> 24) Mod 3)
    Next
    For i = 0 To 196
        ok = 1
        For j = 0 To 3
            If Buf(i + j) <> Pat(j) Then
                ok = 0
                Break
            EndIf
        Next
        If ok <> 0 Then
            If hits = 0 Then
                first = i
            EndIf
            hits = hits + 1
        EndIf
    Next
    Result = (hits << 16) Or first
End Function

' ---- the program ----
Dim i As Byte
Dim s As LongWord
Dim n As Word

Crc16Init()
FillBuf(Buf, 200)
Res(0) = Crc16(Buf, 200)
Res(1) = Crc32(Buf, 128)
Res(2) = Fnv1a(Buf, 200)
Res(3) = Adler32(Buf, 200)

s = 0
For i = 0 To 39
    s = s + ISqrt(NextRnd())
Next
Res(4) = s

For i = 0 To 47
    W(i) = Word(NextRnd())
Next
Insertion(48)
s = SortedSum(48)
For i = 0 To 63
    W(i) = Word(NextRnd() >> 3)
Next
ShellSort(64)
Res(5) = s Xor SortedSum(64)

Res(6) = MatrixTest()
Res(7) = DecimalTest()
Res(8) = Base64Test()
Res(9) = SieveTest()
Res(10) = BitTest()
n = BuildStream()
Res(11) = ParseStream(n)
Res(12) = RingTest()
Res(13) = DivTest()
Res(14) = SineTest()
Res(15) = SearchTest()
