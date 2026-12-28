// Compares cleaned output with the source, using Qt as an independent decoder.
//   compare ORIGINAL_DIR CLEANED_DIR   (cleaned files are named <original>.png)
//   compare --time FILE [WIDTH HEIGHT]
#include <QtGui>
#include <cstdio>

static QImage load(const QString &path, bool *managed) {
  QImageReader reader(path);
  reader.setDecideFormatFromContent(true);
  reader.setAutoTransform(true);
  QImage image = reader.read();
  if (image.isNull()) { *managed = false; return image; }
  *managed = image.colorSpace().isValid() && image.colorSpace() != QColorSpace(QColorSpace::SRgb);
  if (*managed) {
    QImage converted = image.convertedToColorSpace(QColorSpace(QColorSpace::SRgb), QImage::Format_RGBA8888);
    if (!converted.isNull()) return converted;
  }
  return image.convertToFormat(QImage::Format_RGBA8888);
}

int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  if (QString(argv[1]) == "--time") {
    QImageReader reader(argv[2]);
    reader.setDecideFormatFromContent(true);
    // QML asks for the smallest decode that covers the screen.
    if (argc > 4) reader.setScaledSize(reader.size().scaled(atoi(argv[3]), atoi(argv[4]), Qt::KeepAspectRatioByExpanding));
    QElapsedTimer timer; timer.start();
    QImage image = reader.read();
    printf("%s %dx%d %lld ms\n", image.isNull() ? "FAIL" : "ok", image.width(), image.height(), (long long)timer.elapsed());
    return image.isNull();
  }
  QStringList names = QDir(argv[1]).entryList(QDir::Files);
  QMutex mutex; int bad = 0;
  QThreadPool pool; pool.setMaxThreadCount(4);
  for (const QString &name : names) pool.start([&, name] {
    bool managed, ignored;
    QImage a = load(QString(argv[1]) + "/" + name, &managed);
    QImage b = load(QString(argv[2]) + "/" + name + ".png", &ignored);
    QString line; bool flag = true;
    if (a.isNull() || b.isNull()) line = QString("UNREADABLE source=%1 cleaned=%2").arg(!a.isNull()).arg(!b.isNull());
    else if (a.size() != b.size()) line = QString("SIZE %1x%2 vs %3x%4").arg(a.width()).arg(a.height()).arg(b.width()).arg(b.height());
    else {
      quint64 sum = 0, over = 0; int max = 0;
      for (int y = 0; y < a.height(); y++) {
        const uchar *p = a.constScanLine(y), *q = b.constScanLine(y);
        for (int x = 0; x < a.width(); x++, p += 4, q += 4) {
          int worst = abs(p[3] - q[3]);
          if (p[3] || q[3]) for (int c = 0; c < 3; c++) worst = qMax(worst, abs(p[c] - q[c]));
          sum += worst; max = qMax(max, worst); over += worst > 8;
        }
      }
      double pixels = double(a.width()) * a.height(), mean = sum / pixels, share = 100.0 * over / pixels;
      flag = mean > 1.0 || share > 1.0;
      line = QString("mean=%1 max=%2 over8=%3%").arg(mean, 0, 'f', 3).arg(max).arg(share, 0, 'f', 3);
    }
    QMutexLocker lock(&mutex); bad += flag;
    printf("%-5s %-44s %s%s\n", flag ? "DIFF" : "ok", qPrintable(name), qPrintable(line), managed ? " managed" : "");
  });
  pool.waitForDone();
  printf("TOTAL %lld files, %d differ\n", (long long)names.size(), bad);
  return bad != 0;
}
