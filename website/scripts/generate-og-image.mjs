import sharp from "sharp";
import { Resvg } from "@resvg/resvg-js";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import satori from "satori";

const require = createRequire(import.meta.url);
const file = (path) => new URL(`../${path}`, import.meta.url);
const image = (path, type = "png") =>
  `data:image/${type};base64,${readFileSync(file(path)).toString("base64")}`;
const font = (weight) => ({
  name: "Inter",
  weight,
  data: readFileSync(
    require.resolve(
      `@fontsource/inter/files/inter-latin-${weight}-normal.woff`,
    ),
  ),
});

function row(style, ...children) {
  return {
    type: "div",
    props: { style: { display: "flex", ...style }, children },
  };
}

function picker(name, width, height, radius, offset) {
  return {
    type: "img",
    props: {
      src: image(`src/assets/screenshots/${name}.png`),
      width,
      height,
      style: {
        marginLeft: offset,
        borderRadius: radius,
        boxShadow: "0 8px 26px rgba(19, 46, 27, 0.18)",
      },
    },
  };
}

const svg = await satori(
  row(
    {
      width: "100%",
      height: "100%",
      alignItems: "center",
      justifyContent: "space-between",
      padding: "0 72px",
      letterSpacing: "-0.03em",
      background: "linear-gradient(125deg, #ffffff 10%, #e3f3e8 100%)",
      fontFamily: "Inter",
      color: "#19271e",
    },
    row(
      { flexDirection: "column", width: 478 },
      {
        type: "img",
        props: {
          src: image("public/icon.svg", "svg+xml"),
          width: 102,
          height: 102,
        },
      },
      row(
        {
          fontSize: 79,
          fontWeight: 700,
          letterSpacing: "-0.055em",
          marginTop: 22,
        },
        "Switchyard",
      ),
      row(
        {
          fontSize: 35,
          lineHeight: 1.32,
          color: "#455e4c",
          marginTop: 12,
          width: 396,
        },
        "A browser launcher for Linux and macOS.",
      ),
    ),
    row(
      { flexDirection: "column", gap: 40 },
      picker("launcher", 510, 185, 13, 0),
      picker("macos-launcher", 448, 181, 31, 108),
    ),
  ),
  { width: 1200, height: 630, fonts: [font(400), font(700)] },
);

writeFileSync(
  file("public/og-image.png"),
  await sharp(
    new Resvg(svg, { fitTo: { mode: "zoom", value: 3 } }).render().asPng(),
  )
    .resize(1200)
    .png()
    .toBuffer(),
);
