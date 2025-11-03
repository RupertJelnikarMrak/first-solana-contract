use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{self, Mint, Token, TokenAccount, Transfer};

declare_id!("48E42ZqsEJYGryeTAqrcxBpq3eU8wSEUji6iWxyx1ewa");

#[program]
pub mod my_escrow {
    use super::*;

    pub fn create_platform_config(ctx: Context<CreatePlatformConfig>) -> Result<()> {
        let platform_config = &mut ctx.accounts.platform_config;
        platform_config.admin = ctx.accounts.admin.key();
        platform_config.bump = ctx.bumps.platform_config;
        platform_config.fee_vault = ctx.accounts.fee_vault.key();

        Ok(())
    }

    pub fn change_fee_vault(ctx: Context<ChangeFeeVault>) -> Result<()> {
        msg!("Updating platform fee vault...");

        let platform_config = &mut ctx.accounts.platform_config;
        let new_fee_vault = &ctx.accounts.new_fee_vault.key();

        platform_config.fee_vault = new_fee_vault.key();

        msg!("Fee vault updated to: {}", new_fee_vault.key());

        Ok(())
    }

    pub fn initialize(
        ctx: Context<Initialize>,
        initializer_amount: u64,
        taker_amount: u64,
        fee_amount: u64,
    ) -> Result<()> {
        msg!("New escrow account created!");
        msg!("Token vault created!");

        let escrow = &mut ctx.accounts.escrow_account;
        escrow.initializer = ctx.accounts.initializer.key();
        escrow.initializer_amount = initializer_amount;
        escrow.taker_amount = taker_amount;
        escrow.mint_of_token_to_receive = ctx.accounts.mint_of_token_to_receive.key();
        escrow.fee_amount = fee_amount;
        escrow.fee_mint = ctx.accounts.fee_mint.key();
        escrow.bump = ctx.bumps.escrow_account;

        Ok(())
    }

    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        msg!("Depositing {} tokens into the vault...", amount);

        let cpi_accounts = Transfer {
            from: ctx.accounts.initializer_token_account.to_account_info(),
            to: ctx.accounts.token_vault.to_account_info(),
            authority: ctx.accounts.initializer.to_account_info(),
        };

        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new(cpi_program, cpi_accounts);

        token::transfer(cpi_context, amount)?;

        msg!("Deposit successful!");
        Ok(())
    }

    pub fn cancel(ctx: Context<Cancel>) -> Result<()> {
        msg!("Cancelling escrow and refunding initializer...");

        let escrow_account = &mut ctx.accounts.escrow_account;
        let initializer = &ctx.accounts.initializer;
        let token_vault = &ctx.accounts.token_vault;

        let bump = escrow_account.bump;
        let signer: &[&[&[u8]]] = &[&[b"escrow", initializer.key.as_ref(), &[bump]]];

        let cpi_accounts = Transfer {
            from: token_vault.to_account_info(),
            to: ctx.accounts.initializer_token_account.to_account_info(),
            authority: escrow_account.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);

        token::transfer(cpi_context, token_vault.amount)?;

        msg!("Tokens refunded successfully.");

        let cpi_accounts = anchor_spl::token::CloseAccount {
            account: token_vault.to_account_info(),
            destination: initializer.to_account_info(),
            authority: escrow_account.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);

        anchor_spl::token::close_account(cpi_context)?;

        msg!("Token vault closed.");

        Ok(())
    }

    pub fn take_trade<'a, 'b, 'c, 'info>(
        ctx: Context<'a, 'b, 'c, 'info, TakeTrade<'info>>,
    ) -> Result<()> {
        msg!("Taking trade...");

        // Transfer tokens from taker to initializer
        let cpi_accounts = Transfer {
            from: ctx.accounts.taker_token_account.to_account_info(),
            to: ctx.accounts.initializer_token_account.to_account_info(),
            authority: ctx.accounts.taker.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_context, ctx.accounts.escrow_account.taker_amount)?;

        // Transfer tokens from vault to taker
        let bump = ctx.accounts.escrow_account.bump;
        let signer: &[&[&[u8]]] = &[&[b"escrow", ctx.accounts.initializer.key.as_ref(), &[bump]]];
        let cpi_accounts = Transfer {
            from: ctx.accounts.token_vault.to_account_info(),
            to: ctx.accounts.taker_token_account_a.to_account_info(),
            authority: ctx.accounts.escrow_account.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_context, ctx.accounts.escrow_account.initializer_amount)?;

        // Transfer fees from taker to fee_vault
        let cpi_accounts = Transfer {
            from: ctx.accounts.taker_fee_token_account.to_account_info(),
            to: ctx.accounts.fee_vault.to_account_info(),
            authority: ctx.accounts.taker.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_context = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_context, ctx.accounts.escrow_account.fee_amount)?;

        msg!("Trade successful!");
        Ok(())
    }
}

#[account]
pub struct PlatformConfig {
    pub admin: Pubkey,
    pub bump: u8,
    pub fee_vault: Pubkey,
}

#[account]
pub struct EscrowAccount {
    pub initializer: Pubkey,
    pub initializer_amount: u64,
    pub taker_amount: u64,
    pub mint_of_token_to_receive: Pubkey,
    pub fee_amount: u64,
    pub fee_mint: Pubkey,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct CreatePlatformConfig<'info> {
    #[account(
        init_if_needed,
        payer = admin,
        space = 8 + 32 + 1 + 32,
        seeds = [b"config"],
        bump,
    )]
    pub platform_config: Account<'info, PlatformConfig>,

    #[account(
        init_if_needed,
        payer = admin,
        associated_token::mint = fee_mint,
        associated_token::authority = platform_config,
    )]
    pub fee_vault: Account<'info, TokenAccount>,

    #[account(mut)]
    pub admin: Signer<'info>,

    pub fee_mint: Account<'info, Mint>,
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct ChangeFeeVault<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        mut,
        seeds = [b"config"],
        bump = platform_config.bump,
        constraint = platform_config.admin == admin.key() @ ErrorCode::InvalidAdmin
    )]
    pub platform_config: Account<'info, PlatformConfig>,

    /// CHECK: This is the new fee vault account. We are only saving
    /// its public key to the platform_config.
    pub new_fee_vault: AccountInfo<'info>,
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = initializer,
        space = 145,
        seeds = [b"escrow", initializer.key().as_ref()],
        bump
    )]
    pub escrow_account: Account<'info, EscrowAccount>,

    #[account(
        init_if_needed,
        payer = initializer,
        associated_token::mint = mint_of_token_to_hold,
        associated_token::authority = escrow_account,
    )]
    pub token_vault: Account<'info, TokenAccount>,

    #[account(mut)]
    pub initializer: Signer<'info>,

    pub mint_of_token_to_hold: Account<'info, Mint>,
    pub mint_of_token_to_receive: Account<'info, Mint>,
    pub fee_mint: Account<'info, Mint>,
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(mut)]
    pub initializer: Signer<'info>,

    #[account(
        mut,
        constraint = initializer_token_account.mint == mint_of_token_to_hold.key(),
        constraint = initializer_token_account.owner == initializer.key(),
    )]
    pub initializer_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        seeds = [b"escrow", initializer.key().as_ref()],
        bump = escrow_account.bump,
        constraint = escrow_account.initializer == initializer.key(),
    )]
    pub escrow_account: Account<'info, EscrowAccount>,

    #[account(
        mut,
        constraint = token_vault.owner == escrow_account.key(),
        constraint = token_vault.mint == mint_of_token_to_hold.key()
    )]
    pub token_vault: Account<'info, TokenAccount>,

    pub mint_of_token_to_hold: Account<'info, Mint>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct Cancel<'info> {
    #[account(mut)]
    /// CHECK: This is the original initializer who will receive the rent funds
    pub initializer: Signer<'info>,

    #[account(
        mut,
        close = initializer,
        seeds = [b"escrow", initializer.key().as_ref()],
        bump = escrow_account.bump,
        constraint = escrow_account.initializer == initializer.key(),
    )]
    pub escrow_account: Account<'info, EscrowAccount>,

    #[account(
        mut,
        constraint = token_vault.owner == escrow_account.key(),
        constraint = token_vault.mint == initializer_token_account.mint,
        constraint = token_vault.amount > 0,
    )]
    pub token_vault: Account<'info, TokenAccount>,

    #[account(
        mut,
        constraint = initializer_token_account.owner == initializer.key(),
        constraint = initializer_token_account.mint == token_vault.mint,
    )]
    pub initializer_token_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct TakeTrade<'info> {
    #[account(mut)]
    pub taker: Signer<'info>,

    #[account(
        mut,
        constraint = taker_token_account.mint == escrow_account.mint_of_token_to_receive
    )]
    pub taker_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        constraint = taker_token_account_a.mint == token_vault.mint
    )]
    pub taker_token_account_a: Account<'info, TokenAccount>,

    #[account(
        mut,
        constraint = taker_fee_token_account.mint == escrow_account.fee_mint
    )]
    pub taker_fee_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        constraint = initializer_token_account.mint == escrow_account.mint_of_token_to_receive,
        constraint = initializer_token_account.owner == initializer.key(),
    )]
    pub initializer_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        seeds = [b"escrow", initializer.key().as_ref()],
        bump = escrow_account.bump,
        constraint = escrow_account.initializer == initializer.key(),
    )]
    pub escrow_account: Account<'info, EscrowAccount>,

    #[account(
        mut,
        constraint = token_vault.owner == escrow_account.key(),
    )]
    pub token_vault: Account<'info, TokenAccount>,

    #[account(mut)]
    /// CHECK: This is not dangerous because we are not closing the account
    pub initializer: AccountInfo<'info>,

    #[account(
        seeds = [b"config"],
        bump = platform_config.bump,
    )]
    pub platform_config: Account<'info, PlatformConfig>,

    #[account(
        mut,
        constraint = fee_vault.key() == platform_config.fee_vault @ ErrorCode::InvalidFeeVault
    )]
    pub fee_vault: Account<'info, TokenAccount>,

    pub fee_mint: Account<'info, Mint>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

#[error_code]
pub enum ErrorCode {
    #[msg("Insufficient funds in fee vault.")]
    InsufficientFunds,

    #[msg("Invalid fee vault")]
    InvalidFeeVault,

    #[msg("Invalid admin")]
    InvalidAdmin,
}
