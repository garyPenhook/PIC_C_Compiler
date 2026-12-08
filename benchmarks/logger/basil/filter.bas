' A median of three takes out the spikes; a moving average of eight smooths what is left.
Module filter

Dim last1(3) As Word
Dim last2(3) As Word
Dim ring(24) As Word
Dim sum(3) As Word
Dim pos(3) As Byte

Public Sub FilterInit()
    Dim i As Byte
    For i = 0 To 23
        ring(i) = 0
    Next
    For i = 0 To 2
        last1(i) = 0
        last2(i) = 0
        sum(i) = 0
        pos(i) = 0
    Next
End Sub

Function Median3(ByVal a As Word, ByVal b As Word, ByVal c As Word) As Word
    Dim t As Word
    If a > b Then
        t = a
        a = b
        b = t
    EndIf
    If b > c Then
        b = c
    EndIf
    If a > b Then
        Result = a
    Else
        Result = b
    EndIf
End Function

Public Function FilterStep(ByVal ch As Byte, ByVal x As Word) As Word
    Dim m As Word
    Dim at As Byte
    m = Median3(x, last1(ch), last2(ch))
    at = ch * 8 + pos(ch)
    last2(ch) = last1(ch)
    last1(ch) = x
    sum(ch) = sum(ch) - ring(at) + m
    ring(at) = m
    pos(ch) = (pos(ch) + 1) And 7
    Result = sum(ch) >> 3
End Function
