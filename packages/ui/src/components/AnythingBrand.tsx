import React from "react";

export const AnythingLogo: React.FC<{ size?: number }> = ({ size = 34 }) => {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 150 150"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-label="Anything Logo"
      style={{ flexShrink: 0 }}
    >
      <rect
        x="2"
        y="2"
        width="146"
        height="146"
        rx="34"
        fill="#FFFFFF"
        stroke="#E5D2FB"
        strokeWidth="4"
      />
      <g transform="translate(15,15) scale(0.8)">
        <path
          d="M62 6 L87 6 L144 143 L121 143 L103 101 L114 101 L114 87 L100 87 L74.5 24 L49 87 L35 87 L35 101 L46 101 L28 143 L5 143 Z"
          fill="#7A00D1"
        />
        <path
          d="M73.5 76.0 Q77.9 84.6 81.6 91.3 Q89.1 92.8 98.7 94.3 Q91.9 101.2 86.6 106.8 Q87.6 114.4 89.1 123.9 Q80.4 119.6 73.5 116.3 Q66.6 119.6 57.9 123.9 Q59.4 114.4 60.4 106.8 Q55.1 101.2 48.3 94.3 Q57.9 92.8 65.4 91.3 Q69.1 84.6 73.5 76.0 Z"
          fill="#C788FF"
        />
      </g>
    </svg>
  );
};

export const DeviceTrioIllustration: React.FC = () => (
  <svg width="208" height="72" viewBox="0 0 208 72" fill="none" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
    <circle cx="104" cy="36" r="56" stroke="#7A00D1" strokeOpacity="0.12" strokeWidth="1.2" />
    <circle cx="104" cy="36" r="38" stroke="#C788FF" strokeOpacity="0.28" strokeWidth="1.2" />
    {/* Laptop */}
    <rect x="64" y="12" width="80" height="50" rx="6" fill="#F3EBFF" stroke="#7A00D1" strokeWidth="2.4" />
    <path d="M54 63H154" stroke="#7A00D1" strokeWidth="3.2" strokeLinecap="round" />
    <path d="M98 44L104 30L110 44" stroke="#7A00D1" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" />
    <circle cx="104" cy="40" r="2.2" fill="#C788FF" />
    {/* Phone */}
    <rect x="38" y="26" width="26" height="40" rx="5" fill="#FBF9FF" stroke="#7A00D1" strokeWidth="2.3" />
    <path d="M47 50L51 41L55 50" stroke="#7A00D1" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
    <circle cx="51" cy="47.5" r="1.7" fill="#C788FF" />
    {/* Tablet */}
    <rect x="142" y="22" width="32" height="44" rx="5" fill="#FBF9FF" stroke="#7A00D1" strokeWidth="2.3" />
    <path d="M154 48L158 39L162 48" stroke="#7A00D1" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
    <circle cx="158" cy="45.5" r="1.8" fill="#C788FF" />
  </svg>
);
