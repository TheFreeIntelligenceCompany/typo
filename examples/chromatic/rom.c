// Typo for Game Boy Color. The cartridge owns the controls, consent and LCD.
// Only the companion has network and audio access. No cartridge RAM or saves.
#include <gb/gb.h>
#include <gb/cgb.h>
#include <stdint.h>
#include "tiles.h"

enum Screen {
    HOME, PHONE, HELP, CONSENT, LINKING, QR, MIC_OPENING, RECORDING,
    TRANSCRIBING, EDITING, REVIEW, SENDING, ANSWER, PROBLEM, DISCONNECT, POLICY, OPEN_POLICY, COST
};
enum Request { CONNECT = 1, RECORD, STOP, EDIT, SEND, CANCEL, PREVIOUS, NEXT,
    SIGN_OUT, RESUME, TERMS, PRIVACY, CLOSE_POLICY, END_SESSION };
enum Event { SHOW_QR = 1, LINKED, LISTENING, DRAFT, REPLY, FAILED, BACK, PROCESSING, SHOW_POLICY };
enum Color { INK, LILAC, MINT, PEACH, PAPER, GREEN, SUBTLE, LIGHT };

// One command and one response at a time. See link.js. The host writes the
// content before publishing an event; the ROM clears it only after drawing.
typedef struct {
    uint8_t magic[4], request, event, attached, screen, page, pages, signed_in, draft;
    uint8_t reserved[4];
    uint8_t text[18 * 11];
    uint8_t padding[42];
    uint8_t qr[144 * 8]; // 12 x 12 one-bit tiles at $c900
} Mailbox;
static volatile Mailbox __at (0xc800) link;

#define DARK RGB(3, 3, 6)
#define CREAM RGB(31, 30, 27)
#define LAVENDER RGB(23, 20, 31)
#define AQUA RGB(12, 29, 23)
#define APRICOT RGB(31, 17, 10)
#define PAIR(bg, fg) bg, bg, fg, fg
static const palette_color_t palette[] = {
    PAIR(DARK, CREAM), PAIR(DARK, LAVENDER), PAIR(DARK, AQUA),
    PAIR(DARK, APRICOT), PAIR(RGB_WHITE, RGB_BLACK), PAIR(AQUA, DARK),
    PAIR(DARK, RGB(19, 19, 23)), PAIR(LAVENDER, DARK)
};

static uint8_t previous, host, pulse;
static uint8_t row[20];

static void line(uint8_t x, uint8_t y, uint8_t color, const char *s) {
    uint8_t n = 0, c;
    while (*s && n < 20 - x) {
        c = *s++;
        row[n++] = c >= 32 && c < 127 ? c - 32 : '?' - 32;
    }
    if (n) {
        set_bkg_tiles(x, y, n, 1, row);
        fill_bkg_rect_attributes(x, y, n, 1, color);
    }
}

static void band(uint8_t y, uint8_t color, const char *s) {
    fill_bkg_rect_attributes(0, y, 20, 1, color);
    line(1, y, color, s);
}

static void image(uint8_t x, uint8_t y, uint8_t w, uint8_t h, uint8_t color, const uint8_t *bits) {
    uint8_t tile = 112;
    set_bkg_1bpp_data(tile, w * h, bits);
    fill_bkg_rect_attributes(x, y, w, h, color);
    while (h--) {
        for (uint8_t i = 0; i < w; i++) row[i] = tile++;
        set_bkg_tiles(x, y++, w, 1, row);
    }
}

static void page_number(uint8_t x, uint8_t n) {
    char num[] = "  0";
    num[2] += n % 10;
    if (n >= 10) num[1] = '0' + n / 10 % 10;
    if (n >= 100) num[0] = '0' + n / 100;
    line(x, 14, MINT, num);
}

static void text_page(void) {
    const volatile uint8_t *p = link.text;
    for (uint8_t y = 2; y < 13; y++) {
        for (uint8_t x = 0; x < 18; x++) {
            uint8_t c = *p++;
            row[x] = (c >= 32 && c <= 126) ? c - 32 : 0;
        }
        set_bkg_tiles(1, y, 18, 1, row);
    }
    if (link.pages > 1) {
        line(1, 14, LILAC, "< > Pages");
        page_number(11, link.page);
        line(14, 14, SUBTLE, "/");
        page_number(15, link.pages);
    }
}

static void show(uint8_t screen) {
    DISPLAY_OFF;
    fill_bkg_rect(0, 0, 20, 18, 0);
    fill_bkg_rect_attributes(0, 0, 20, 18, INK);
    if ((link.screen == QR || link.screen == POLICY) && screen != link.screen) {
        // Discard all one-time QR tiles even when the next page has no image.
        for (uint8_t i = 0; i < 144; i++) set_bkg_1bpp_data(112 + i, 1, typeface);
    }
    switch (screen) {
    case HOME:
        image(4, 2, 11, 4, LILAC, logo);
        if (host) {
            line(2, 7, link.signed_in ? MINT : SUBTLE,
                link.signed_in ? "FreePi   Online" : "FreePi Signed out");
            line(2, 10, GREEN, " A ");
            line(6, 10, INK, "Speak");
            line(2, 12, LIGHT, " B ");
            line(6, 12, INK, "Type or ring");
            line(2, 14, PEACH, "START");
            line(8, 14, INK, link.signed_in ? "Sign out" : "Sign in");
        } else {
            line(3, 7, MINT, "Game Boy Color");
            line(2, 10, INK, "Open the Mac app");
            line(2, 11, INK, "for chat & voice.");
            line(1, 14, PEACH, "START  Phone login");
        }
        band(17, LIGHT, "SELECT   How to");
        break;
    case PHONE:
    case QR:
    case POLICY:
        band(0, GREEN, screen == PHONE ? "FreePi   On phone" : "FreePi   Scan code");
        image(4, 2, 12, 12, PAPER, screen == PHONE ? phone_qr : (const uint8_t *)link.qr);
        if (screen == QR) {
            line(1, 15, INK, "Match");
            line(8, 15, MINT, (const char *)link.text);
        } else if (screen == POLICY) {
            line(2, 15, INK, "Read");
            line(7, 15, MINT, (const char *)link.text);
        } else {
            line(1, 15, INK, "Phone login only");
        }
        band(17, LIGHT, "B  Back");
        break;
    case HELP:
        band(0, LIGHT, "Typo   How to");
        line(1, 2, INK, "Open Typo on Mac");
        line(1, 3, INK, "for voice & chat.");
        line(1, 5, MINT, "START  Sign in");
        line(1, 6, INK, "Scan with a phone.");
        line(1, 7, INK, "Match the code.");
        line(1, 9, MINT, "A  Start/stop mic");
        line(1, 10, MINT, "B  Type / dictate");
        line(1, 12, INK, "Review, then send.");
        line(1, 14, SUBTLE, "No chat on a bare");
        line(1, 15, SUBTLE, "cartridge.");
        band(17, LIGHT, "B  Back");
        break;
    case CONSENT:
        band(0, LIGHT, "FreePi   Sign in");
        line(1, 2, INK, "FreePi shows ads");
        line(1, 3, INK, "and may train on");
        line(1, 4, INK, "your data.");
        line(1, 6, MINT, "Minimum age");
        line(1, 7, INK, "US 13, EEA/UK 16,");
        line(1, 8, INK, "18 elsewhere.");
        line(1, 10, MINT, "Read on phone");
        line(1, 11, LILAC, "< Terms  > Privacy");
        line(1, 13, INK, "Accept for your");
        line(1, 14, INK, "FreePi account?");
        band(17, GREEN, "A  Accept   B  No");
        break;
    case REVIEW:
        band(0, LIGHT, "Review draft");
        text_page();
        line(1, 16, SUBTLE, "SELECT  Discard");
        band(17, GREEN, "A  Next    B  Edit");
        break;
    case COST:
        band(0, LIGHT, "FreePi   Confirm");
        line(1, 2, INK, "FreePi tries a");
        line(1, 3, INK, "free route first.");
        line(1, 5, PEACH, "If it fails,");
        line(1, 6, INK, "FreePi may spend");
        line(1, 7, INK, "bonus or purchased");
        line(1, 8, INK, "account credits.");
        line(1, 12, MINT, link.signed_in ? "Send this prompt?" : "Sign in to send.");
        line(1, 15, SUBTLE, "B  Back to draft");
        band(17, GREEN, link.signed_in ? "START   Send once" : "START   Sign in");
        break;
    case ANSWER:
        band(0, GREEN, "Typo   Reply");
        text_page();
        band(17, LIGHT, "A  Speak   B  Home");
        break;
    case PROBLEM:
        band(0, LIGHT, "Typo   Try again");
        text_page();
        band(17, GREEN, link.draft ? "B  Back to draft" : "B  Home");
        break;
    case DISCONNECT:
        band(0, LIGHT, "FreePi   Sign out");
        line(1, 6, INK, "End this chat and");
        line(1, 7, INK, "sign out here?");
        band(17, GREEN, "A  Yes      B  No");
        break;
    default:
        band(0, LIGHT, "Typo   FreePi");
        if (screen == RECORDING) {
            line(3, 5, PEACH, "MIC ON   30s max");
            line(3, 7, INK, "Speak now");
            line(3, 12, SUBTLE, "Local Whisper");
            band(17, GREEN, "A  Stop  B  Cancel");
        } else {
            const char *status = screen == LINKING ? "Getting QR code" :
                screen == OPEN_POLICY ? "Opening QR code" :
                screen == MIC_OPENING ? "Opening Mac mic" :
                screen == TRANSCRIBING ? "Transcribing" :
                screen == EDITING ? "Edit on your Mac" : "Asking FreePi";
            line(2, 7, INK, status);
            if (screen == EDITING) line(2, 10, SUBTLE, "Type or dictate.");
            band(17, LIGHT, screen == SENDING ? "B  End chat" : "B  Cancel");
        }
        break;
    }
    link.screen = screen;
    pulse = 0;
    SHOW_BKG;
    DISPLAY_ON;
}

static void request(uint8_t command, uint8_t screen) {
    show(screen);
    link.request = command;
}

static void back(void) {
    if (host) link.request = RESUME;
    else show(HOME);
}

static void press(uint8_t keys) {
    uint8_t screen = link.screen;
    if (link.request) return;
    if (screen == HOME) {
        if (keys & J_SELECT) show(HELP);
        else if (keys & J_START) show(!host ? PHONE : link.signed_in ? DISCONNECT : CONSENT);
        else if (!host) show(HELP);
        else if (keys & J_A) request(RECORD, MIC_OPENING);
        else if (keys & J_B) request(EDIT, EDITING);
    } else if (screen == CONSENT || screen == DISCONNECT) {
        if (keys & J_B) back();
        else if (screen == CONSENT && (keys & J_LEFT)) request(TERMS, OPEN_POLICY);
        else if (screen == CONSENT && (keys & J_RIGHT)) request(PRIVACY, OPEN_POLICY);
        else if (keys & J_A) {
            if (screen == CONSENT) request(CONNECT, LINKING);
            else request(SIGN_OUT, HOME);
        }
    } else if (screen == POLICY || screen == OPEN_POLICY) {
        if (keys & J_B) request(CLOSE_POLICY, CONSENT);
    } else if (screen == COST) {
        if (keys & J_B) back();
        else if (keys & J_START) {
            if (link.signed_in) request(SEND, SENDING);
            else show(CONSENT);
        }
    } else if (screen == REVIEW || screen == ANSWER) {
        if (keys & (J_LEFT | J_UP)) link.request = PREVIOUS;
        else if (keys & (J_RIGHT | J_DOWN)) link.request = NEXT;
        else if (screen == REVIEW) {
            if (keys & J_SELECT) request(CANCEL, HOME);
            else if (keys & J_B) request(EDIT, EDITING);
            else if (keys & J_A) show(COST);
        } else if (keys & J_B) back();
        else if (keys & J_A) request(RECORD, MIC_OPENING);
    } else if (screen == HELP || screen == PHONE || screen == PROBLEM) {
        if (keys & J_B) back();
    } else if (keys & J_B) request(CANCEL, HOME);
    else if (screen == RECORDING && (keys & J_A)) request(STOP, TRANSCRIBING);
}

static void receive(void) {
    switch (link.event) {
    case SHOW_QR: show(QR); break;
    case SHOW_POLICY: show(POLICY); break;
    case LINKED: case BACK: show(HOME); break;
    case LISTENING: show(RECORDING); break;
    case DRAFT: show(REVIEW); break;
    case REPLY: show(ANSWER); break;
    case FAILED: show(PROBLEM); break;
    case PROCESSING: show(TRANSCRIBING); break;
    }
    link.event = 0;
}

void main(void) {
    DISPLAY_OFF;
    set_bkg_palette(0, 8, palette);
    set_1bpp_colors(3, 0);
    set_bkg_1bpp_data(0, 95, typeface);
    link.request = link.event = link.attached = link.signed_in = link.draft = 0;
    link.page = link.pages = 0;
    link.screen = HOME;
    show(HOME);
    link.magic[0] = 'T';
    link.magic[1] = 'Y';
    link.magic[2] = 'P';
    link.magic[3] = 1;
    for (;;) {
        vsync();
        uint8_t keys = joypad(), down = keys & ~previous;
        previous = keys;
        if (host != link.attached) {
            host = link.attached;
            show(HOME);
        } else if ((down & J_B) && !link.request &&
            (link.screen == LINKING || link.screen == QR || link.screen == SENDING)) {
            // Back acts on the visible screen, even if approval just arrived.
            link.event = 0;
            request(END_SESSION, HOME);
        } else if (link.event) receive();
        else if (down) press(down);
        else if ((link.screen == LINKING || link.screen == RECORDING ||
            link.screen == TRANSCRIBING || link.screen == SENDING) && ++pulse % 12 == 0) {
            line(7, 9, MINT, (pulse / 12) % 2 ? "  ... " : " ...  ");
        }
    }
}
