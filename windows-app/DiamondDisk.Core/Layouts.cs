namespace DiamondDisk.Core;

public readonly record struct LayoutRect(double X, double Y, double W, double H);

public static class Layouts
{
    public static List<LayoutRect> Squarify(IReadOnlyList<double> sizes, double x, double y, double w, double h)
    {
        var n = sizes.Count;
        var output = Enumerable.Repeat(new LayoutRect(x, y, 0, 0), n).ToList();
        if (n == 0 || w <= 0 || h <= 0) return output;
        var total = sizes.Sum();
        if (total <= 0 || double.IsNaN(total)) return output;
        var scale = (w * h) / total;
        var areas = sizes.Select(s => s * scale).ToArray();
        double cx = x, cy = y, cw = w, ch = h;
        var start = 0;
        while (start < n)
        {
            var shortSide = Math.Min(cw, ch);
            if (shortSide <= 0) break;
            var end = start + 1;
            var rowSum = areas[start];
            var rowMin = areas[start];
            var rowMax = areas[start];
            var best = Worst(rowSum, rowMin, rowMax, shortSide);
            while (end < n)
            {
                var a = areas[end];
                var cand = Worst(rowSum + a, Math.Min(rowMin, a), Math.Max(rowMax, a), shortSide);
                if (cand > best) break;
                best = cand;
                rowSum += a;
                rowMin = Math.Min(rowMin, a);
                rowMax = Math.Max(rowMax, a);
                end++;
            }
            if (cw >= ch)
            {
                var colW = Math.Min(cw, rowSum / ch);
                var iy = cy;
                for (var i = start; i < end; i++)
                {
                    var ih = rowSum > 0 ? ch * areas[i] / rowSum : 0;
                    output[i] = new LayoutRect(cx, iy, colW, ih);
                    iy += ih;
                }
                cx += colW; cw -= colW;
            }
            else
            {
                var rowH = Math.Min(ch, rowSum / cw);
                var ix = cx;
                for (var i = start; i < end; i++)
                {
                    var iw = rowSum > 0 ? cw * areas[i] / rowSum : 0;
                    output[i] = new LayoutRect(ix, cy, iw, rowH);
                    ix += iw;
                }
                cy += rowH; ch -= rowH;
            }
            start = end;
        }
        return output;
    }

    static double Worst(double sum, double minA, double maxA, double side)
    {
        var s2 = sum * sum;
        var side2 = side * side;
        if (minA <= 0 || s2 <= 0) return double.PositiveInfinity;
        return Math.Max(side2 * maxA / s2, s2 / (side2 * minA));
    }

    public static List<(double Start, double End)> Sunburst(IReadOnlyList<ulong> sizes, ulong total)
    {
        var arcs = new List<(double, double)>();
        if (total == 0) return arcs;
        double cursor = 0;
        foreach (var size in sizes)
        {
            if (size == 0) continue;
            var sweep = Math.Tau * size / total;
            arcs.Add((cursor, cursor + sweep));
            cursor += sweep;
        }
        return arcs;
    }

    public static List<(double X0, double X1)> Icicle(IReadOnlyList<ulong> sizes, ulong total, double width)
    {
        var cells = new List<(double, double)>();
        if (total == 0 || width <= 0) return cells;
        double x = 0;
        foreach (var size in sizes)
        {
            if (size == 0) continue;
            var w = width * size / total;
            cells.Add((x, x + w));
            x += w;
        }
        return cells;
    }

    public static List<(double X, double Y, double R)> PackCircles(IReadOnlyList<ulong> sizes)
    {
        var circles = sizes.Select(s => (X: 0.0, Y: 0.0, R: Math.Sqrt(Math.Max(1UL, s)))).ToList();
        if (circles.Count == 0) return circles;
        if (circles.Count == 1) return circles;
        circles[0] = (-circles[1].R, 0, circles[0].R);
        circles[1] = (circles[0].R, 0, circles[1].R);
        var cursor = circles[1].X + circles[1].R;
        for (var i = 2; i < circles.Count; i++)
        {
            cursor += circles[i].R;
            circles[i] = (cursor, 0, circles[i].R);
            cursor += circles[i].R;
        }
        return circles;
    }

    public static string MiddleTruncate(string name, int maxChars)
    {
        if (name.Length <= maxChars || maxChars < 3) return name;
        var keep = maxChars - 1;
        var head = (keep + 1) / 2;
        var tail = keep / 2;
        return name[..head] + "…" + name[^tail..];
    }
}
