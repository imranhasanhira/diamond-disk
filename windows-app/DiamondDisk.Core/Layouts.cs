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

    /// <summary>
    /// Deterministic spring-packed Bubble Physics layout for Space Map and Analyzer visualization.
    /// Produces finite, non-overlapping radii scaled cleanly into <paramref name="width"/> x <paramref name="height"/>.
    /// </summary>
    public static List<(double X, double Y, double R)> BubblePhysicsLayout(
        IReadOnlyList<ulong> sizes,
        double width,
        double height)
    {
        var result = new List<(double X, double Y, double R)>(sizes.Count);
        if (sizes.Count == 0 || width <= 0 || height <= 0) return result;
        var maxSize = Math.Max(1.0, sizes.Max(s => (double)s));
        var baseR = Math.Min(width, height) * 0.16;
        var cx = width * 0.5;
        var cy = height * 0.5;

        // Place in golden-angle spiral then relax overlaps deterministically.
        const double golden = 2.399963229728653;
        for (var i = 0; i < sizes.Count; i++)
        {
            var frac = Math.Sqrt(Math.Max(0.05, sizes[i] / maxSize));
            var r = Math.Max(18.0, baseR * frac);
            var dist = i == 0 ? 0.0 : (r * 0.9 + Math.Sqrt(i) * baseR * 0.55);
            var angle = i * golden;
            result.Add((cx + Math.Cos(angle) * dist, cy + Math.Sin(angle) * dist, r));
        }

        for (var iter = 0; iter < 18; iter++)
        {
            for (var i = 0; i < result.Count; i++)
            {
                var (xi, yi, ri) = result[i];
                // Gentle pull toward center.
                xi += (cx - xi) * 0.04;
                yi += (cy - yi) * 0.04;
                for (var j = 0; j < result.Count; j++)
                {
                    if (i == j) continue;
                    var (xj, yj, rj) = result[j];
                    var dx = xi - xj;
                    var dy = yi - yj;
                    var dist = Math.Sqrt(dx * dx + dy * dy);
                    var minDist = ri + rj + 6.0;
                    if (dist < minDist)
                    {
                        if (dist < 0.001) { dx = 1; dy = 0; dist = 1; }
                        var push = (minDist - dist) * 0.35;
                        xi += dx / dist * push;
                        yi += dy / dist * push;
                    }
                }
                xi = Math.Clamp(xi, ri + 6, Math.Max(ri + 6, width - ri - 6));
                yi = Math.Clamp(yi, ri + 6, Math.Max(ri + 6, height - ri - 6));
                result[i] = (xi, yi, ri);
            }
        }
        return result;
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
