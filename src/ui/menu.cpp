#include "ui/menu.h"

#include <algorithm>

#include "ui/hud.h"

namespace qw {

void Menu::backspace() {
    if (input.empty()) return;
    size_t i = input.size() - 1;
    while (i > 0 && (static_cast<unsigned char>(input[i]) & 0xC0) == 0x80) i--;  // whole UTF-8 sequence
    input.resize(i);
}

void Menu::build(Overlay& o, const Font& f, int width, int height) {
    const float W = static_cast<float>(width), H = static_cast<float>(height), lh = static_cast<float>(f.lineHeight());
    const uint8_t shade[4] = {0, 0, 0, 140}, panel[4] = {14, 18, 24, 235}, accent[4] = {40, 170, 230, 255};
    const uint8_t field[4] = {32, 38, 48, 255}, button[4] = {28, 34, 44, 255}, hot[4] = {40, 170, 230, 255};
    const uint8_t white[4] = {235, 235, 235, 255}, dim[4] = {140, 150, 160, 255}, warn[4] = {240, 120, 90, 255};
    overlayRect(o, 0, 0, W, H, shade);
    const float pw = std::min(W - 40, 520.0f), pad = 20;
    const float bh = lh + 18;
    buttons_.clear();
    buttons_.push_back({"Abrir / conectar", Action::Open, 0, 0, 0, 0});
    if (canResume) buttons_.push_back({"Voltar", Action::Resume, 0, 0, 0, 0});
    buttons_.push_back({"Sair", Action::Quit, 0, 0, 0, 0});
    const float ph = pad + lh * 1.6f + pad + lh + 8 + bh + lh + 8 + pad + buttons_.size() * (bh + 10) + pad;
    const float px = (W - pw) / 2, py = std::max(10.0f, (H - ph) / 2);
    overlayRect(o, px, py, pw, ph, panel);
    overlayRect(o, px, py, 4, ph, accent);
    float y = py + pad;
    f.draw(o, px + pad, y, "QWNext", white);
    y += lh * 1.6f;
    f.draw(o, px + pad, y, "Servidor (host:porta) ou demo (.qwd)", dim);
    y += lh + 8;
    overlayRect(o, px + pad, y, pw - 2 * pad, bh, field);
    f.draw(o, px + pad + 10, y + 9, input + "_", white);
    y += bh + 4;
    if (!status.empty()) f.draw(o, px + pad, y, status, warn);
    y += lh + 4 + pad;
    for (size_t i = 0; i < buttons_.size(); i++) {
        Button& b = buttons_[i];
        b.x = px + pad; b.y = y; b.w = pw - 2 * pad; b.h = bh;
        overlayRect(o, b.x, b.y, b.w, b.h, static_cast<int>(i) == hover_ ? hot : button);
        f.draw(o, b.x + (b.w - f.width(b.label)) / 2, b.y + 9, b.label, white);
        y += bh + 10;
    }
}

Menu::Action Menu::click(float x, float y) const {
    for (const Button& b : buttons_)
        if (x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h) return b.action;
    return Action::None;
}

bool Menu::buttonCentre(Action a, float& x, float& y) const {
    for (const Button& b : buttons_)
        if (b.action == a) { x = b.x + b.w / 2; y = b.y + b.h / 2; return true; }
    return false;
}

void Menu::hover(float x, float y) {
    hover_ = -1;
    for (size_t i = 0; i < buttons_.size(); i++) {
        const Button& b = buttons_[i];
        if (x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h) hover_ = static_cast<int>(i);
    }
}

}  // namespace qw
