import React from "react";

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md" | "lg";
}

export const Button: React.FC<ButtonProps> = ({
  variant = "secondary",
  size = "md",
  className = "",
  children,
  type = "button",
  ...rest
}) => {
  return (
    <button
      type={type}
      className={`any-btn any-btn--${variant} any-btn--${size} ${className}`.trim()}
      {...rest}
    >
      {children}
    </button>
  );
};
