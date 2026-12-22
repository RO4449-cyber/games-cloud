import clsx from "clsx";
import appIcon from "../assets/app-icon.png";
import symbol from "../assets/logo-symbol.png";

/** The full app icon (dark squircle + mark), as shipped in the bundle. */
export function AppIcon({ size = 32, className }: { size?: number; className?: string }) {
  return <img src={appIcon} width={size} height={size} alt="" draggable={false} className={clsx("shrink-0 select-none", className)} />;
}

/** Just the mark, for placing on our own surfaces. */
export function LogoMark({ size = 24, className }: { size?: number; className?: string }) {
  return <img src={symbol} height={size} style={{ height: size, width: "auto" }} alt="" draggable={false} className={clsx("shrink-0 select-none", className)} />;
}
