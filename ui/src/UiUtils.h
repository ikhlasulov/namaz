#pragma once

#include <QByteArray>
#include <QColor>
#include <QFont>
#include <QIcon>
#include <QJsonObject>
#include <QString>
#include <QStringList>

class QFormLayout;
class QGridLayout;
class QLabel;
class QTableWidget;
class QWidget;
class QDialogButtonBox;
class QMessageBox;

namespace Ui {

// Payload a second launch writes to the running instance's local socket.
//
// The running instance only reacts to a connection that carries data, so a
// launcher click (which passes no arguments) must not produce an empty
// payload: it would open the socket, send nothing and look like a dead icon.
// The explicit "show" command brings the existing window back.
QByteArray instanceCommand(const QStringList &arguments);

// Give OK/Apply/Cancel the interface language explicitly.  The platform theme
// inside Flatpak does not necessarily use Qt's own translation catalogues, so
// the standard buttons can stay in the system language even when the rest of
// the window is translated.
void localizeStandardButtons(QDialogButtonBox *buttons);

// The same for the standard buttons of a QMessageBox (Yes, No, Cancel, OK).
void localizeMessageBox(QMessageBox *box);

// Resolve a Breeze icon by name, falling back to the application style.
QIcon themeIcon(const QString &name, const QString &fallback = QString());

// Application icon: theme icon, bundled resource, then style fallback.
QIcon appIcon();

// Scale a font relative to the system font.  Never hard-code point sizes.
QFont scaledFont(const QFont &base, qreal factor, bool bold = false);

// Like scaledFont(), but with tabular figures so a changing clock does not
// shift the surrounding layout.
QFont tabularFont(const QFont &base, qreal factor, bool bold = false);

// A small, secondary caption that follows the system palette.
void styleCaption(QLabel *label);

// Locale-aware time formatting.  Negative seconds mean "not available".
// The 12/24-hour choice is global; `withSeconds` is honoured only when the
// selected format includes seconds (the clock, not the prayer tables).
QString formatTime(int seconds, bool withSeconds = false);

// 0 = 12-hour with seconds, 1 = 12-hour, 2 = 24-hour, 3 = 24-hour with
// seconds.  Called once when the preferences are loaded/applied.
void setTimeFormat(int format);
QString formatCountdown(int seconds);

// Stable English source strings translated with the current UI language.
QString prayerName(int index);
QString hijriMonthName(int month);
QString methodName(int method);
QString methodShortName(int method);

// Locale-aware Gregorian + Hijri date line from the core `date` object.
QString formatDateLine(const QJsonObject &date);
// The Hijri part alone (empty when Hijri display is disabled or unavailable).
QString formatHijriLine(const QJsonObject &date);

// A translucent accent used only as a row tint, never as text colour.
QColor tintColor(const QColor &base, int alpha = 38);

// Mix two opaque colours; amount 0 returns `first`, 1 returns `second`.
// Useful for deriving subtle zebra/outline colours from palette roles.
QColor mixColor(const QColor &first, const QColor &second, qreal amount);

// One spacing scale for the whole application (logical pixels):
// 4 tight related elements, 8 inside a group, 12 between neighbours,
// 16 inside main sections, 24 between independent blocks.
int spacingTight();
int pageMargin();
int groupSpacing();
int controlSpacing();
int sectionSpacing();
int blockSpacing();

// Compact form/grid defaults.  No QSS: only layout metrics are touched.
void compactForm(QFormLayout *layout);
void compactGrid(QGridLayout *layout);

// Configure a table for compact, HIG-friendly rows.  The row height follows
// the system font instead of stretching to fill the viewport.
void compactTable(QTableWidget *table, int rowPadding = 8);

// Give an input a KDE-like preferred width instead of letting it grow to the
// whole dialog.  Values are in device-independent pixels.
void setFieldWidth(QWidget *widget, int width);

}  // namespace Ui
